#!/usr/bin/env python3
"""poll.py — read-only candidate discovery for the opencode claimant.

Prints one JSON object:
  {
    "queues": {<queue>: {"claimed": n, "candidates": [...],
               "stuck_bound": [...], "stale_binding": [...]}, ...},
    "candidates": [ {id, queue, status, priority, worker_id, lane_id,
                     lease_until, lane, stage, session_id, issue,
                     issue_number, packet, attempts, max_attempts,
                     title, dedupe_key} ... ],
                                              # progress.lane ==
                                              # "opencode", stage
                                              # handed_off/launch_failed,
                                              # no session_id; status
                                              # "claimed", or "handed_off"
                                              # for a task resting in
                                              # the handoff sink (#8234;
                                              # is_handoff_waiting)
    "stuck_bound": [ {id, queue, ..., session_id, session_updated} ... ],
                                              # bound tasks whose session
                                              # looks never-prompted and
                                              # dead: lease expired, no
                                              # terminal marker, not in the
                                              # server's active set, silent
                                              # >= ACTIVE_WINDOW_MS (#4758).
                                              # Candidates for the prompt.md
                                              # recovery rule ONLY -- the
                                              # claimant must still verify
                                              # zero messages before acting.
    "stale_binding": [ {id, queue, ..., ledger_session_id,
                        ledger_readable} ... ],
                                              # candidate-shaped rows whose
                                              # progress.session_id is clear
                                              # but whose lane-ledger row
                                              # still binds a session
                                              # (#5508), plus — with
                                              # ledger_readable false —
                                              # candidate-shaped rows whose
                                              # binding could not be read at
                                              # all. Never launch candidates:
                                              # re-offering a ledger-bound
                                              # task double-executes it.
    "ledger_readable": bool                  # the lane-ledger read
                                              # behind stale_binding;
                                              # false fails every candidate
                                              # closed (see fetch below)
    "live_root_sessions": int | null,        # all root sessions;
                                              # null = server unreadable
    "active_root_sessions": int | null,      # CLAIMANT roots still
                                              # active (see
                                              # count_active_claimant_roots):
                                              # scheduled fleet sessions
                                              # (lane runners, the
                                              # claimant's own fire,
                                              # sweeps) are outside the
                                              # cap (#5016, ruling
                                              # session-cap-5016)
    "cap": 36,
    "concurrency_cap": 36,
     "cap_room": int | null,                  # CAP - active claimant
                                              # roots; null when count
                                              # unknown
     "pilot_cap_comparison": {
       "proposed_cap": 4,
       "observed_active_claimant_roots": int | null,
       "available_slots": int | null,
       "over_cap_by": int | null
     }                                        # advisory only (#1658)
  }

Read-only by construction: claimed rows come from the queue-broker's
`/list` endpoint with `rich: true` (the same broker the repo-queue
binary fronts; the binary's list verb prints a human table, so the
JSON rows the classifiers read only exist on this route — #7325),
lane-ledger rows from a SELECT via the D1 gateway Hrana API (#5508;
the broker's /lane route assigns and is never used as a read), and
session state from GETs to the laptop OpenCode server. The claimant treats a null cap_room as NO
launch room: an unreadable session list or active set must never
become a launch decision.

The reads themselves are independent, so main() runs them
concurrently (#13135): the session list, the active set and every
queue's row reads overlap, and the ledger read starts the moment
the queue reads land. Each read is bounded at its transport (the
*_READ_TIMEOUT_S constants) and a read slower than SLOW_READ_MS
leaves a recorded slow-read note (see _timed_read).

The pure classification functions (is_candidate, is_active_root,
count_active_roots, count_active_claimant_roots, is_scheduled_session,
summarize_cap, parse_lease_ms, is_stuck_bound) are the contract
test_poll.py pins; claimant.py counts through the same functions so
the two entry points cannot diverge in shape.
"""

import base64
import json
import http.client
import os
import re
import subprocess
import socket
import sys
import tempfile
import time
import urllib.request
import urllib.error
import urllib.parse
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path


def _required_home() -> Path:
    """Home per the #5762 home-resolution contract (code#8221): a
    non-empty HOME, or a named error -- never the passwd fallback
    Path.home() applies when HOME is unset. The claimant is fired
    programmatically (OpenChamber cron), a context with no HOME
    guarantee, and every path anchored below is fleet state."""
    home = os.environ.get("HOME")
    if not home:
        raise RuntimeError(
            "HOME is unset or empty: opencode-claimant cannot resolve "
            "its state paths (#5762 home-resolution contract)"
        )
    return Path(home)


HOME_DIR = _required_home()


QUEUES = [
    "repo-health-code-pilot",
    "repo-health-opencode-pilot",
    "repo-health-openchamber-pilot",
    "repo-health-nix-pilot",
]
CAP = 36
CONCURRENCY_CAP = CAP
# #1658 measurement only: never used for operational launch decisions.
PILOT_PROPOSED_CAP = 4
# A root session counts toward the cap only while it is active: no
# terminal marker and recent activity. GET /api/session returns every
# finished-but-unarchived session forever (50 roots at the #3026 gate
# check, 46 of them finished), so counting all roots pins cap_room at
# 0 and deadlocks the claimant. A finished session carries time.idle
# and an outcome; a running one carries neither. A marker-less session
# silent longer than this window is indistinguishable from a zombie
# whose client died mid-run, so it stops counting too — the claimant
# fires every 10 min and a working session updates far more often.
ACTIVE_WINDOW_MS = 30 * 60 * 1000
# A root in the server's active set normally counts no matter what its
# stored markers say (a resumed session keeps an earlier run's idle
# marker). But `/api/session/active` also keeps reporting sessions whose
# client died mid-run: #5016's zombie sat there for ~18 hours, silent,
# with no outcome and no idle marker, holding a cap slot. OpenCode
# refreshes `time.updated` on every step, so a session whose clock has
# not moved for this long is a zombie, not work. Two hours is 4x the
# 30-minute marker window and far beyond any single legitimate silent
# step (the longest builds are held under the fleet build lock and
# still emit progress), so a live session can never be mistaken for
# this. Releasing a slot only changes cap accounting; it never kills
# the session, so the blast radius of a false positive is one extra
# launch slot, not lost work.
ACTIVE_SET_STALE_MS = 2 * 60 * 60 * 1000

# Ruling `session-cap-5016` (#5016): the cap is the claimant's launch
# budget. Every fleet-scheduled session is infrastructure, outside it:
# scheduled lane runners ("Queue lane (scheduled) - ..."), the
# claimant's own fire ("Opencode lane claimant/executor - ..."), the
# conductor and the sweeps all carry metadata.openchamber.kind ==
# "scheduled". The title prefixes are the fallback for legacy rows
# written before OpenChamber stamped that marker.
SCHEDULED_TITLE_PREFIXES = (
    "Queue lane (scheduled)",
    "Opencode lane claimant/executor",
)

# Packaged fleet binary via its repo-queue argv0 alias
# (~/.local/bin/repo-queue -> ~/.local/bin/fleet); the hand-built
# ~/fleet-brokers/bin tree was retired by the code#5362 cutover
# (task 12731).
REPO_QUEUE_CMD = HOME_DIR / ".local" / "bin" / "repo-queue"
PRIMARY_CLONE = HOME_DIR / "git" / "code"

# Queue-broker coordinates for the rich /list read, mirroring the
# fleet client's own resolution (pkgs/fleet crates/fleet-queue
# client.rs): REPO_QUEUE_BROKER_URL or ~/.config/repo-queue/broker-url
# for the URL, REPO_QUEUE_TOKEN_FILE or ~/.config/queue-broker/token
# for the client token. The token is read at call time, travels in the
# X-Agent-Token header exactly as the binary sends it, and is never
# logged.
BROKER_URL_FILE = HOME_DIR / ".config" / "repo-queue" / "broker-url"
BROKER_TOKEN_FILE = HOME_DIR / ".config" / "queue-broker" / "token"
# One page at the broker's own maximum (LIST_LIMIT_MAX = 500 in
# client.rs). A queue's claimed set is far smaller; and a short page
# could only ever under-report candidates, never invent one.
LIST_LIMIT = 500

# Per-read timeouts (#13135): every external read below is bounded at
# its transport, so one slow backend degrades the poll — fail-closed
# None/[] plus the recorded notes — instead of silently eating the
# claimant's gate budget. The values are the historical ones; the
# broker's 30s is pinned by test_poll_transport.py.
SERVER_READ_TIMEOUT_S = 15  # one OpenCode server GET (one session page)
BROKER_READ_TIMEOUT_S = 30  # one queue-broker /list POST
LEDGER_READ_TIMEOUT_S = 60  # the D1-gateway ledger SELECT
# A read slower than this earns a recorded slow-read note (stderr +
# slow_reads()) even when it succeeds: the degradation signal must be
# visible in the claimant fire log before a read gets anywhere near
# its timeout, not only after it fails.
SLOW_READ_MS = 5000

# Read-only lane-ledger read for the #5508 stale-binding check. The
# native queue now lives behind the D1 gateway's Hrana-compatible API;
# use its per-database token, not the legacy Turso hostname or the
# broker's /lane route (which assigns a lane and is a write).
LEDGER_D1_URL = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
LEDGER_D1_URL_ENV = "FLEET_QUEUE_D1_URL"
LEDGER_TOKEN_NAME = "turso.fleet-queue-rw-token"
LEDGER_TOKEN_ENV = "FLEET_QUEUE_D1_TOKEN"
FLEET_CMD = HOME_DIR / "tools" / "fleet"

OPENCODE_URL = os.environ.get("OPENCODE_URL", "http://127.0.0.1:13420")
AUTH_FILE = os.environ.get(
    "OPENCODE_AUTH_FILE",
    str(HOME_DIR / ".local/state/opencode/service-prod.json"),
)

UUID_LANE = re.compile(
    r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
)


def is_candidate(row):
    """A claimed task is a claimant candidate iff the opencode execution
    lane was assigned (progress.lane, stamped by assign_repo_task_lane
    since migration 0021), no session is bound yet, and the claiming
    lane is not itself an OpenChamber scheduled lane. OpenChamber lanes
    ARE opencode sessions executing their own claims, so a claimant
    launch for one would double-execute; they are registered in
    agent.lanes under their scheduled-task UUIDs, while Muse shift
    lanes use short ids (code-a, opencode-a, ...) and legacy claims
    carry no lane id at all."""
    prog = row.get("progress") or {}
    if prog.get("lane") != "opencode" or prog.get("session_id"):
        return False
    # The claiming lane must have RECORDED its yield (instruction
    # section 1b: checkpoint stage "handed_off"). Assignment alone is
    # not a handoff: lanes on pre-1b instructions assign and then work
    # the task themselves, and a launch into a task whose lane is
    # mid-work double-executes it (first live batch, 2026-11-02:
    # tasks 5565/5867/6397 were launched while their claiming lanes
    # worked/parked/failed them in parallel). The recorded yield is
    # the only launch-safe signal. Stage "launch_failed" is the other
    # launch-safe yield: the claimant's own recovery rule (#4758)
    # atomically cleared both progress and ledger bindings after
    # verifying/removing the old session, which is exactly the state a
    # relaunch needs.
    if prog.get("stage") not in ("handed_off", "launch_failed"):
        return False
    lane_id = row.get("lane_id")
    if lane_id and UUID_LANE.match(lane_id):
        return False
    return True


def is_stale_binding(row, binding):
    """True iff a candidate-shaped row's lane-ledger row still binds a
    session (#5508).

    progress.session_id and the ledger binding are cleared together by
    the correct terminal paths, so a row whose progress reads unbound
    while repo_task_lane_ledger still carries a session_id is the
    divergence the claimant used to re-offer forever: it would launch
    a session the ledger (and any #8210 transfer) still treats as
    bound. `binding` is the task's ledger dict, or None when the task
    has no ledger row (never bound — not stale). Ledger UNREADABILITY
    is a fetch-level fact (fetch_ledger_bindings returns None), never
    decided here."""
    prog = row.get("progress") or {}
    if prog.get("lane") != "opencode" or prog.get("session_id"):
        return False
    if not isinstance(binding, dict):
        return False
    return bool(binding.get("session_id"))


_POLL_DEADLINE = None


def _poll_timeout(default):
    if _POLL_DEADLINE is None:
        return default
    remaining = _POLL_DEADLINE - time.monotonic()
    if remaining <= 0:
        raise TimeoutError("poll budget exhausted")
    return min(default, remaining)


def _poll_phase(name):
    if _POLL_DEADLINE is not None:
        print(f"claimant-poll-phase:{name}", file=sys.stderr, flush=True)
        _poll_timeout(30)


def _ledger_url():
    """Resolve the production D1 route or a loopback-only test endpoint."""
    url = os.environ.get(LEDGER_D1_URL_ENV, LEDGER_D1_URL).rstrip("/")
    parsed = urllib.parse.urlsplit(url)
    production = (
        parsed.scheme == "https"
        and parsed.hostname == "d1-gateway.developing-today.workers.dev"
        and parsed.port in (None, 443)
        and parsed.path == "/db/fleet-queue"
    )
    loopback_test = (
        parsed.scheme == "http"
        and parsed.hostname in ("127.0.0.1", "localhost", "::1")
        and parsed.port is not None
        and parsed.path == "/db/fleet-queue"
    )
    if (
        not (production or loopback_test)
        or parsed.username
        or parsed.password
        or parsed.query
        or parsed.fragment
    ):
        raise ValueError("invalid fleet-queue D1 gateway URL")
    return url


def _ledger_token():
    """Resolve the D1 gateway's per-database token without logging it."""
    token = os.environ.get(LEDGER_TOKEN_ENV, "").strip()
    if token:
        return token
    result = subprocess.run(
        [str(FLEET_CMD), "secrets", "get", LEDGER_TOKEN_NAME],
        capture_output=True,
        text=True,
        timeout=_poll_timeout(LEDGER_READ_TIMEOUT_S),
    )
    if result.returncode != 0:
        raise RuntimeError("could not resolve the fleet-queue D1 credential")
    lines = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    token = lines[-1] if lines else ""
    if not token:
        raise RuntimeError("empty fleet-queue D1 credential")
    return token


def _ledger_value(cell):
    if not isinstance(cell, dict):
        raise ValueError("invalid Hrana cell")
    kind = cell.get("type")
    value = cell.get("value")
    if kind == "null" or value is None:
        return None
    if kind == "integer":
        return int(value)
    if kind == "float":
        return float(value)
    if kind in ("text", "blob"):
        return value
    raise ValueError("unknown Hrana cell type")


class _NoLedgerRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def fetch_ledger_bindings(task_ids):
    """task id -> lane-ledger dict for the given tasks, read-only.

    One SELECT against repo_task_lane_ledger through the D1 gateway's
    Hrana pipeline. Returns {} when no task has a ledger row, and None
    when the read fails in any way — token, transport, HTTP, or malformed
    response: the claimant fails closed rather than launch a task it
    cannot prove unbound. Ids are coerced to int before they reach SQL;
    anything uncoercible is skipped."""
    ids = []
    for task_id in task_ids or []:
        try:
            ids.append(int(task_id))
        except (TypeError, ValueError):
            continue
    if not ids:
        return {}
    sql = (
        "select task_id, session_id, assigned_lane, executed_lane, "
        "updated_at from repo_task_lane_ledger where task_id in ("
        + ",".join(str(i) for i in sorted(set(ids)))
        + ");"
    )
    try:
        body = json.dumps(
            {
                "requests": [
                    {"type": "execute", "stmt": {"sql": sql, "args": []}},
                    {"type": "close"},
                ]
            }
        ).encode()
        request = urllib.request.Request(
            _ledger_url() + "/v2/pipeline",
            data=body,
            headers={
                "Authorization": f"Bearer {_ledger_token()}",
                "Content-Type": "application/json",
                "User-Agent": "fleet-d1-client/1",
            },
        )
        opener = urllib.request.build_opener(_NoLedgerRedirect())
        with opener.open(
            request, timeout=_poll_timeout(LEDGER_READ_TIMEOUT_S)
        ) as response:
            payload = json.load(response)
        results = payload.get("results") if isinstance(payload, dict) else None
        if not isinstance(results, list) or not results:
            return None
        first = results[0]
        if not isinstance(first, dict) or first.get("type") != "ok":
            return None
        result = first.get("response", {}).get("result")
        if not isinstance(result, dict):
            return None
        columns = [column.get("name") for column in result.get("cols", [])]
        expected = [
            "task_id",
            "session_id",
            "assigned_lane",
            "executed_lane",
            "updated_at",
        ]
        if columns != expected:
            return None
        bindings = {}
        for raw in result.get("rows", []):
            if not isinstance(raw, list) or len(raw) != len(expected):
                return None
            cells = [_ledger_value(cell) for cell in raw]
            task_id = int(cells[0])
            bindings[task_id] = dict(zip(expected[1:], cells[1:]))
        return bindings
    except Exception:
        return None


def apply_ledger_filter(rows, bindings):
    """Split candidate-shaped rows into (launchable, stale) by ledger.

    `rows` are rows already shaped like candidates (is_candidate or
    is_handoff_waiting true). bindings is fetch_ledger_bindings'
    result: a dict (possibly empty) when the ledger was read, None
    when it was not. Fail closed: with bindings None, NOTHING is
    launchable — every candidate-shaped row is reported stale with
    ledger_readable False, because an unreadable ledger can never
    prove a task unbound. With a read ledger, a row is stale iff its
    ledger row still binds a session (is_stale_binding)."""
    if bindings is None:
        return [], list(rows)
    launchable, stale = [], []
    for row in rows:
        binding = bindings.get(row.get("id"))
        if is_stale_binding(row, binding):
            stale.append(row)
        else:
            launchable.append(row)
    return launchable, stale


def parse_lease_ms(value):
    """ISO-8601 lease_until -> epoch ms, or None when unparseable.

    An unparseable lease is never 'expired': the recovery rule below
    acts on a row only when every fact about it is verified, and a
    lease it cannot read is a fact it does not have."""
    if not isinstance(value, str) or not value:
        return None
    text = value[:-1] + "+00:00" if value.endswith("Z") else value
    try:
        dt = datetime.fromisoformat(text)
    except ValueError:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return int(dt.timestamp() * 1000)


def _session_timing(session):
    """(idle, updated_ms) for a session entry, or None when its timing
    cannot be read (#6868).

    Readable: `time` absent/None (timeless: updated_ms 0, matching the
    pinned timeless-entry behaviour), or a dict whose present
    updated/created values are numbers (bool is not a number here).
    The updated/created choice keeps the historical `or` chain: the
    first present non-zero numeric value wins, absent stamps read 0.

    Unreadable (None): `time` present but not an object, or a present
    updated/created value of a non-numeric shape (string, list, dict,
    bool). Callers fail closed on None: the entry is never counted as
    known-inactive (cap counts go unknown instead) and never
    classified stuck-bound on timing evidence it does not have."""
    t = session.get("time")
    if t is None:
        t = {}
    if not isinstance(t, dict):
        return None
    updated = 0
    for key in ("updated", "created"):
        v = t.get(key)
        if v is None:
            continue
        if isinstance(v, bool) or not isinstance(v, (int, float)):
            return None
        if v:
            updated = v
            break
    return t.get("idle"), updated


def is_stuck_bound(row, session, active_ids, now_ms):
    """True iff a claimed opencode-lane task is bound to a session that
    looks created-but-never-prompted and dead (#4758): the task's lease
    has expired, the bound session is present in the server's list as a
    root with NO terminal marker (no time.idle, no outcome), it is NOT
    in the server's active set, and it has been silent for at least
    ACTIVE_WINDOW_MS (the same 30-minute window the cap counter uses
    for zombies -- one threshold, not two).

    Fail closed on every unknown: a session missing from the list is
    the gone-session case (step 1's relaunch rule owns it, not this
    one), and an unreadable active set (active_ids None) can never
    prove the session is not live. Zero messages is NOT decidable from
    the session list; poll.py only surfaces the candidate and the
    claimant must verify zero messages before acting (prompt.md step
    1). A live, progressing bound session never satisfies this: recent
    activity, active-set membership, or any terminal marker vetoes."""
    prog = row.get("progress") or {}
    if prog.get("lane") != "opencode":
        return False
    session_id = prog.get("session_id")
    if not session_id:
        return False
    lease_ms = parse_lease_ms(row.get("lease_until"))
    if lease_ms is None or lease_ms > now_ms:
        return False
    if session is None or not is_root_session(session):
        return False
    if active_ids is None or session_id in active_ids:
        return False
    timing = _session_timing(session)
    if timing is None:
        return False
    idle, updated = timing
    if idle or session.get("outcome"):
        return False
    return now_ms - updated >= ACTIVE_WINDOW_MS


def is_root_session(s):
    return isinstance(s, dict) and not s.get("parentID") and not s.get("parent_id")


def is_scheduled_session(s):
    """True iff `s` is a fleet-SCHEDULED session: infrastructure that
    is outside the claimant's launch cap (#5016, ruling
    `session-cap-5016`).

    The machine-readable marker is `metadata.openchamber.kind ==
    "scheduled"`, stamped by OpenChamber on every scheduled task's
    session (lane runners, the claimant fire itself, the conductor,
    the sweeps — verified live 2026-11-16 across 366 roots). The
    title prefixes fall back for legacy rows created before that
    marker existed. Unknown/malformed metadata is NOT scheduled:
    counting an extra root can only tighten the cap, never
    manufacture room."""
    if not isinstance(s, dict):
        return False
    metadata = s.get("metadata")
    openchamber = metadata.get("openchamber") if isinstance(metadata, dict) else None
    if isinstance(openchamber, dict) and openchamber.get("kind") == "scheduled":
        return True
    title = s.get("title")
    if isinstance(title, str):
        return title.startswith(SCHEDULED_TITLE_PREFIXES)
    return False


def is_claimant_root_session(s):
    """A root session that consumes a claimant cap slot: work the
    claimant owns. Scheduled fleet roots never do (see
    is_scheduled_session)."""
    return is_root_session(s) and not is_scheduled_session(s)


def _active_root_state(s, now_ms, active_ids=None):
    """True (proven active), False (proven inactive), or None (the
    entry's timing cannot be read, so its activity is UNKNOWN — see
    _session_timing; #6868)."""
    if not is_root_session(s):
        return False
    # The server's active set is authoritative: a RESUMED session keeps
    # its stored outcome/idle from the earlier run while it is mid-run
    # again (the aggregator's mapper overrides stored outcomes the same
    # way, pm-stack/aggregator/src/sources/opencode.ts). Membership
    # counts the root no matter what its stored markers say — unless
    # the session's clock has not moved for ACTIVE_SET_STALE_MS, the
    # zombie case the active set cannot express (#5016: ~18h silent,
    # no outcome, no idle, still "running"). An entry whose timing is
    # unreadable keeps membership: cap counts stay conservative.
    if active_ids is not None and s.get("id") in active_ids:
        timing = _session_timing(s)
        if timing is None:
            return True
        _idle, updated = timing
        if updated and now_ms - updated >= ACTIVE_SET_STALE_MS:
            return False
        return True
    # Terminal markers are decidable without a readable clock
    # (#8853): a finished root stays finished even when its
    # timestamps are malformed — checking timing first made one
    # such root report the whole cap unknown and block every
    # launch. A root with malformed timing and NO terminal marker
    # still falls through to the fail-closed None below.
    t = s.get("time")
    if (isinstance(t, dict) and t.get("idle")) or s.get("outcome"):
        return False
    timing = _session_timing(s)
    if timing is None:
        return None
    idle, updated = timing
    if idle or s.get("outcome"):
        return False
    return now_ms - updated < ACTIVE_WINDOW_MS


def is_active_root(s, now_ms, active_ids=None):
    return _active_root_state(s, now_ms, active_ids) is True


def count_active_roots(sessions, now_ms, active_ids=None):
    """Count of proven-active roots, or None when any root's activity
    is unknown (#6868): an unreadable entry must never be silently
    counted as inactive, which would manufacture cap room."""
    states = [_active_root_state(s, now_ms, active_ids) for s in sessions]
    if any(state is None for state in states):
        return None
    return sum(1 for state in states if state)


def count_active_claimant_roots(sessions, now_ms, active_ids=None):
    """Active roots that consume a claimant cap slot (#5016, ruling
    `session-cap-5016`): claimant work roots only.

    Scheduled fleet sessions are filtered out BEFORE classification,
    so a malformed timing on a lane runner can no longer make the cap
    unknown either — it was never the claimant's slot to lose."""
    claimant_roots = [s for s in sessions if is_claimant_root_session(s)]
    return count_active_roots(claimant_roots, now_ms, active_ids)


def summarize_cap(sessions, active_ids, now_ms):
    """(live_root_sessions, active_claimant_roots, cap_room).

    Either server read failing makes the active count UNKNOWN, never
    zero: a resumed root's stored markers read as finished, so falling
    back to markers alone when /api/session/active is unreadable could
    report cap_room 12 over 12 running sessions. Unknown propagates as
    None and the claimant launches nothing — the same fail-closed rule
    the session list itself has always had.

    `live_root_sessions` stays every root (a census fact); only the
    counted active set is narrowed to claimant roots (#5016)."""
    if sessions is None:
        return None, None, None
    roots = [s for s in sessions if is_root_session(s)]
    if active_ids is None:
        return len(roots), None, None
    active = count_active_claimant_roots(roots, now_ms, active_ids)
    if active is None:
        return len(roots), None, None
    return len(roots), active, max(0, CAP - active)


def summarize_queue_bound_roots(
    sessions,
    active_ids,
    now_ms,
    per_queue,
    read_errors,
    binding_gaps=(),
):
    """Advisory set census from existing snapshots; never a launch/compliance gate.

    Counts are distinct known-bound active claimant roots, not proof of which
    queue spawned a session. Conflicting queues are not attributed. Any evidence
    gap makes exact counts unknown; lower bounds remain explicitly labelled.
    No slots are calculated, even for a complete snapshot.
    """
    gaps = list(binding_gaps)
    bindings = {}
    for queue, (claimed, handed_off, _shaped) in per_queue.items():
        if read_errors.get(queue):
            gaps.append(
                {
                    "reason": "unreadable_queue",
                    "queue": queue,
                    "errors": read_errors[queue],
                }
            )
        for row in claimed + handed_off:
            if not isinstance(row, dict):
                gaps.append({"reason": "malformed_binding", "queue": queue})
                continue
            progress = row.get("progress")
            evidence = {"queue": queue, "task_id": row.get("id")}
            if not isinstance(progress, dict):
                gaps.append({"reason": "malformed_binding", **evidence})
                continue
            sid = progress.get("session_id")
            if sid is not None and (not isinstance(sid, str) or not sid.strip()):
                gaps.append({"reason": "malformed_binding", **evidence})
                continue
            # Record all bindings to detect conflicting attribution, including
            # rows on another execution lane; only opencode bindings count.
            if sid:
                bindings.setdefault(sid, {}).setdefault(queue, set()).add(
                    progress.get("lane") == "opencode"
                )
            elif progress.get("lane") == "opencode":
                gaps.append({"reason": "missing_binding", **evidence})

    if sessions is None:
        gaps.append({"reason": "unreadable_sessions"})
    if active_ids is None:
        gaps.append({"reason": "unreadable_active_ids"})
    by_id = {}
    for session in sessions or []:
        sid = session.get("id") if isinstance(session, dict) else None
        if not isinstance(sid, str) or not sid:
            gaps.append({"reason": "malformed_session_details"})
            continue
        if sid in by_id and session != by_id[sid]:
            gaps.append({"reason": "ambiguous_session_details", "session_id": sid})
            by_id[sid] = None
        elif sid not in by_id:
            by_id[sid] = session
    for sid in sorted(set(bindings) | set(active_ids or [])):
        if sid not in by_id:
            gaps.append({"reason": "missing_session_details", "session_id": sid})

    known = {queue: set() for queue in per_queue}
    for sid, session in by_id.items():
        if session is None or not is_claimant_root_session(session):
            continue
        state = _active_root_state(session, now_ms, active_ids)
        if state is None:
            gaps.append({"reason": "unknown_activity", "session_id": sid})
            continue
        if not state:
            continue
        queues = bindings.get(sid, {})
        if len(queues) > 1:
            gaps.append(
                {
                    "reason": "ambiguous_binding",
                    "session_id": sid,
                    "queues": sorted(queues),
                }
            )
        elif not queues or not any(next(iter(queues.values()))):
            gaps.append({"reason": "missing_binding", "session_id": sid})
        elif active_ids is not None:
            known[next(iter(queues))].add(sid)
    complete = not gaps
    return {
        "status": "advisory_complete" if complete else "incomplete",
        "not_compliance_proof": True,
        "binding_source": "claimed_and_handed_off_progress.session_id",
        "queues": {
            queue: {
                "known_bound_active_roots": len(ids),
                "active_session_ids": sorted(ids),
                "active_roots": len(ids) if complete else None,
            }
            for queue, ids in known.items()
        },
        "evidence_gaps": gaps,
    }


def _server_get(path, *, include_envelope=False, raise_http_errors=False):
    """GET a JSON document from the OpenCode server, or None on any
    failure (missing auth file, server down, non-JSON body)."""
    try:
        with open(AUTH_FILE) as f:
            auth = json.load(f)
    except Exception:
        return None
    credential = auth.get("pass" + "word") if isinstance(auth, dict) else None
    if not credential:
        return None
    req = urllib.request.Request(OPENCODE_URL.rstrip("/") + path)
    token = base64.b64encode(f"opencode:{credential}".encode()).decode()
    req.add_header("Authorization", f"Basic {token}")
    try:
        with urllib.request.urlopen(
            req, timeout=_poll_timeout(SERVER_READ_TIMEOUT_S)
        ) as res:
            data = json.loads(res.read() or "null")
    except urllib.error.HTTPError:
        if raise_http_errors:
            raise
        return None
    except Exception:
        return None
    if not include_envelope and isinstance(data, dict) and "data" in data:
        data = data["data"]
    return data


SESSION_FETCH_LIMIT = 200


def fetch_sessions():
    """The server's COMPLETE session list (GET /api/session), or None
    when completeness cannot be proven.

    The endpoint caps `limit` at 200 and exposes an opaque `cursor.next`
    for subsequent pages. A failed HTTP response is raised so callers
    cannot mistake an unreadable list for an empty or incomplete one.
    Transport/auth failures that do not produce an HTTP response remain
    represented by None, matching the other optional server reads."""
    sessions = []
    cursor = None
    seen_cursors = set()
    while True:
        query = {"limit": SESSION_FETCH_LIMIT}
        if cursor:
            query["cursor"] = cursor
        path = "/api/session?" + urllib.parse.urlencode(query)
        response = _server_get(path, include_envelope=True, raise_http_errors=True)
        if not isinstance(response, dict) or not isinstance(response.get("data"), list):
            return None
        sessions.extend(response["data"])
        page_cursor = response.get("cursor")
        cursor = page_cursor.get("next") if isinstance(page_cursor, dict) else None
        if not cursor:
            return sessions
        if not isinstance(cursor, str) or cursor in seen_cursors:
            return None
        seen_cursors.add(cursor)


def fetch_active_ids():
    """Session ids the server currently holds active (GET
    /api/session/active), or None when unreadable. The response's data
    is a map keyed by session id (a list shape is accepted too)."""
    data = _server_get("/api/session/active")
    if isinstance(data, dict):
        return set(data.keys())
    if isinstance(data, list):
        return {x for x in data if isinstance(x, str)}
    return None


class _UnixHTTPConnection(http.client.HTTPConnection):
    """HTTP framing over the configured broker socket; no DNS/TCP fallback."""

    def __init__(self, socket_path, timeout=30):
        if not socket_path.startswith("/") or "\x00" in socket_path:
            raise ValueError("unix broker URL requires an absolute socket path")
        super().__init__("localhost", timeout=timeout)
        self.socket_path = socket_path

    def connect(self):
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            sock.settimeout(self.timeout)
            sock.connect(self.socket_path)
        except BaseException:
            sock.close()
            raise
        self.sock = sock


def _broker_post(path, body):
    """POST a JSON body to the queue-broker and return the decoded
    response object. Raises on any transport, credential or protocol
    failure — callers fail closed."""
    url = os.environ.get("REPO_QUEUE_BROKER_URL", "").strip()
    if not url:
        url = BROKER_URL_FILE.read_text().strip()
    token_file = os.environ.get("REPO_QUEUE_TOKEN_FILE", "").strip()
    token = (
        Path(token_file).read_text().strip()
        if token_file
        else BROKER_TOKEN_FILE.read_text().strip()
    )
    payload = json.dumps(body).encode()
    headers = {"X-Agent-Token": token, "Content-Type": "application/json"}
    if url.startswith("unix://"):
        # Same HTTP API/auth as TCP, but the URL suffix is a literal socket
        # path, not an HTTP base URL. Never append /list to that filename.
        conn = _UnixHTTPConnection(
            url[len("unix://") :], timeout=_poll_timeout(BROKER_READ_TIMEOUT_S)
        )
        try:
            conn.request("POST", path, body=payload, headers=headers)
            with conn.getresponse() as res:
                # No redirects or fallback to a different broker/auth target.
                if not 200 <= res.status < 300:
                    error = urllib.error.HTTPError(
                        url + path, res.status, res.reason, res.headers, res
                    )
                    # This helper exposes decoded JSON, never an open error
                    # response; close the wrapper as well as the connection.
                    error.close()
                    raise error
                data = json.loads(res.read() or "null")
        finally:
            conn.close()
    else:
        req = urllib.request.Request(
            url.rstrip("/") + path,
            data=payload,
            headers=headers,
            method="POST",
        )
        with urllib.request.urlopen(
            req, timeout=_poll_timeout(BROKER_READ_TIMEOUT_S)
        ) as res:
            data = json.loads(res.read() or "null")
    if isinstance(data, dict) and data.get("ok") is False:
        raise RuntimeError(f"broker {path} failed: {str(data.get('error'))[:200]}")
    return data


# Slow-read notes from the most recent poll cycle (#13135): one
# {"read", "elapsed_ms"} dict per external read that took at least
# SLOW_READ_MS, in completion order. A slow read still returns its
# normal result — the note is the recorded degradation signal (also
# printed to stderr, where the claimant fire log shows it), so a
# backend drifting toward its timeout is visible polls before it
# starts failing closed.
_SLOW_READS = []


def slow_reads():
    """Slow-read notes recorded by the latest poll cycle; empty when
    every read finished inside SLOW_READ_MS."""
    return list(_SLOW_READS)


def _timed_read(name, fn, *args):
    """Run one external read, recording a slow-read note when it takes
    at least SLOW_READ_MS. The result — and any exception — is exactly
    fn's own: timing never changes a read's fail-closed semantics."""
    start = time.monotonic()
    try:
        return fn(*args)
    finally:
        elapsed_ms = int((time.monotonic() - start) * 1000)
        if elapsed_ms >= SLOW_READ_MS:
            _SLOW_READS.append({"read": name, "elapsed_ms": elapsed_ms})
            print(
                f"Note: slow read {name} took {elapsed_ms}ms "
                f"(slow-read threshold {SLOW_READ_MS}ms)",
                file=sys.stderr,
            )


# Read failures from the most recent poll cycle, keyed (queue, status)
# -> first-line error text (#8042). _fetch_rows still returns [] on a
# failure — a queue that cannot be read contributes no candidates and
# no stuck-bound rows, and the cap still fails closed via the session
# reads, so a partial view can never cause a launch by itself — but the
# failure is RECORDED here so main() can publish read_ok per queue and
# a consumer never has to mistake an unread queue for an empty one.
_READ_ERRORS = {}
# Advisory-only raw-shape evidence: normalization must not hide malformed
# bindings, and recording these must not change operational read_ok/candidates.
_BINDING_GAPS = []


def queue_read_errors(queue):
    """Recorded read errors for one queue from the latest poll cycle:
    {status: error text}; empty when every read for the queue succeeded."""
    return {status: err for (q, status), err in _READ_ERRORS.items() if q == queue}


def _fetch_rows(queue, status):
    """Rows of one status for one queue from the broker's rich /list.
    The repo-queue binary's list verb prints a human table, and
    json-parsing it read every queue as empty — the claimant was
    blind from the #5362 cutover until this route was restored
    (#7325/#7375). Returns [] with a warning on any failure: a queue
    that cannot be read contributes no candidates and no stuck-bound
    rows, and the cap still fails closed via the session reads, so a
    partial view can never cause a launch by itself. The failure is
    also recorded in _READ_ERRORS (#8042)."""
    try:
        data = _broker_post(
            "/list",
            {
                "queue": queue,
                "status": status,
                "rich": True,
                "limit": LIST_LIMIT,
            },
        )
    except Exception as e:
        print(f"Warning: Could not poll queue {queue}: {e}", file=sys.stderr)
        _READ_ERRORS[(queue, status)] = str(e)[:200]
        return []
    total = data.get("total") if isinstance(data, dict) else None
    if isinstance(data, dict):
        data = data.get("rows")
    if not isinstance(data, list):
        _READ_ERRORS[(queue, status)] = "unexpected broker response shape"
        return []
    if len(data) >= LIST_LIMIT or (type(total) is int and total > len(data)):
        _READ_ERRORS[(queue, status)] = "broker page may be incomplete"
        return []
    rows = []
    for row in data:
        if not isinstance(row, dict):
            _BINDING_GAPS.append(
                {"reason": "malformed_binding", "queue": queue, "status": status}
            )
            continue
        # Only rows of the requested status are claimant business;
        # when the row carries a status, anything else is skipped.
        if row.get("status") not in (None, status):
            continue
        if row.get("progress") is not None and not isinstance(row["progress"], dict):
            _BINDING_GAPS.append(
                {
                    "reason": "malformed_binding",
                    "queue": queue,
                    "status": status,
                    "task_id": row.get("id"),
                }
            )
        rows.append(normalize_row(row))
    return rows


def fetch_claimed_rows(queue):
    """Claimed rows for one queue (supervision + claimed candidates)."""
    return _fetch_rows(queue, "claimed")


def fetch_handed_off_rows(queue):
    """Handed_off rows for one queue (handoff-sink candidates)."""
    return _fetch_rows(queue, "handed_off")


def is_handoff_waiting(row):
    """A handed_off (sink) row is a claimant candidate iff it is a
    recorded opencode handoff resting in the handoff sink: status
    'handed_off' (#8234), lane opencode, no session bound, and the
    claiming lane is not itself an OpenChamber scheduled lane (the
    same double-execution guard as is_candidate).

    Deliberately NO stage test. Sink membership is the STATUS —
    written once by the broker's park classification, the
    lease-expiry sink return, or the #8234 migration — so this
    reader must not reconstruct it from a stage, and in particular
    must not care whether progress.stage or
    progress.last_checkpoint.stage carries the yield: the broker
    and this poll once read different sources and disagreed about
    a resting row (#8192). For CLAIMED rows the stage test in
    is_candidate stays — there it is the launch-safety contract
    (a lane mid-work must never be launched into); a sink row has
    no lane working it by construction. Historically the sink sat
    in status 'parked' under the park verb's default timer, and
    tasks looped claim -> handoff -> park -> re-claim for days
    (#7907/#6533)."""
    if row.get("status") not in (None, "handed_off"):
        return False
    prog = row.get("progress") or {}
    if prog.get("lane") != "opencode" or prog.get("session_id"):
        return False
    lane_id = row.get("lane_id")
    if lane_id and UUID_LANE.match(lane_id):
        return False
    return True


def normalize_row(row):
    """Ensure a claimed row carries the progress dict the classifiers
    read. Broker rows already do; a flattened row (lane/stage/
    session_id at top level) gets its progress synthesized so either
    shape classifies the same way. Two recorded shapes are lifted to
    where the classifiers look for them:

    - the yield stage: the checkpoint verb records it under
      progress.last_checkpoint.stage, not progress.stage (#7706);
    - the packet: it rides the row's payload column, exposed here as
      `packet` (a text column's string form is parsed tolerantly)."""
    row = dict(row)
    if not isinstance(row.get("progress"), dict):
        row["progress"] = {
            "lane": row.get("lane"),
            "stage": row.get("stage"),
            "session_id": row.get("session_id"),
            "issue_number": row.get("issue_number") or row.get("issue"),
        }
    else:
        row["progress"] = dict(row["progress"])
    prog = row["progress"]
    if not prog.get("stage"):
        last = prog.get("last_checkpoint")
        if isinstance(last, dict) and last.get("stage"):
            prog["stage"] = last["stage"]
    if row.get("packet") is None and row.get("payload") is not None:
        payload = row["payload"]
        if isinstance(payload, str):
            try:
                payload = json.loads(payload)
            except ValueError:
                payload = None
        if isinstance(payload, dict):
            row["packet"] = payload
    return row


def _candidate_entry(row, queue):
    prog = row.get("progress") or {}
    packet = row.get("packet")
    if not isinstance(packet, dict):
        packet = {}
    issue = prog.get("issue_number") or prog.get("issue") or ""
    return {
        "id": row.get("id"),
        "queue": queue,
        "status": row.get("status") or "claimed",
        "priority": row.get("priority"),
        "worker_id": row.get("worker_id"),
        "lane_id": row.get("lane_id"),
        "lease_until": row.get("lease_until"),
        "lane": prog.get("lane"),
        "stage": prog.get("stage"),
        "session_id": None,
        "issue": issue,
        "issue_number": prog.get("issue_number"),
        "packet": packet,
        "resume_session_id": row.get("resume_session_id")
        or packet.get("resume_session_id"),
        "attempts": row.get("attempts", 0),
        "max_attempts": row.get("max_attempts", 5),
        "title": row.get("title"),
        "dedupe_key": row.get("dedupe_key"),
    }


def _stuck_entry(row, queue, session):
    prog = row.get("progress") or {}
    timing = _session_timing(session) if isinstance(session, dict) else None
    sess_updated = timing[1] if timing and timing[1] else None
    issue = prog.get("issue_number") or prog.get("issue") or ""
    return {
        "id": row.get("id"),
        "queue": queue,
        "priority": row.get("priority"),
        "worker_id": row.get("worker_id"),
        "lane_id": row.get("lane_id"),
        "lease_until": row.get("lease_until"),
        "lane": prog.get("lane"),
        "stage": prog.get("stage"),
        "session_id": prog.get("session_id"),
        "session_updated": sess_updated,
        "issue": issue,
        "issue_number": prog.get("issue_number"),
        "attempts": row.get("attempts"),
        "max_attempts": row.get("max_attempts"),
    }


def _stale_binding_entry(row, queue, binding, ledger_readable):
    prog = row.get("progress") or {}
    cleared = prog.get("session_cleared")
    issue = prog.get("issue_number") or prog.get("issue") or ""
    return {
        "id": row.get("id"),
        "queue": queue,
        "priority": row.get("priority"),
        "worker_id": row.get("worker_id"),
        "lane_id": row.get("lane_id"),
        "lease_until": row.get("lease_until"),
        "lane": prog.get("lane"),
        "stage": prog.get("stage"),
        "session_id": None,
        "ledger_session_id": (
            binding.get("session_id") if isinstance(binding, dict) else None
        ),
        "ledger_updated_at": (
            binding.get("updated_at") if isinstance(binding, dict) else None
        ),
        "ledger_readable": bool(ledger_readable),
        "cleared_session_id": (
            cleared.get("session_id") if isinstance(cleared, dict) else None
        ),
        "issue": issue,
        "issue_number": prog.get("issue_number"),
        "attempts": row.get("attempts"),
        "max_attempts": row.get("max_attempts"),
    }


def get_candidates(rows):
    """Unbound opencode-lane candidates from claimed rows."""
    return [r for r in rows if is_candidate(r)]


def get_handed_off_candidates(rows):
    """Unbound opencode-lane candidates from handoff-sink rows."""
    return [r for r in rows if is_handoff_waiting(r)]


def get_stuck_bound(rows, session_by_id, active_ids, now_ms):
    """Bound tasks whose sessions look never-prompted and dead."""
    stuck = []
    for r in rows:
        session_id = (r.get("progress") or {}).get("session_id")
        if session_id and is_stuck_bound(
            r, session_by_id.get(session_id), active_ids, now_ms
        ):
            stuck.append(r)
    return stuck


def get_active_root_session_count():
    """Count of active CLAIMANT root sessions, or -1 when either server
    read fails (the sentinel claimant.py's cap_step has always used).
    Counting is count_active_claimant_roots: scheduled fleet sessions
    (lane runners, the claimant's own fire) are outside the cap per
    ruling `session-cap-5016` (#5016)."""
    sessions = fetch_sessions()
    if sessions is None:
        return -1
    active_ids = fetch_active_ids()
    if active_ids is None:
        return -1
    count = count_active_claimant_roots(sessions, int(time.time() * 1000), active_ids)
    return -1 if count is None else count


def main():
    global _POLL_DEADLINE
    raw_budget = os.environ.get("OPENCODE_CLAIMANT_POLL_SECONDS")
    _POLL_DEADLINE = (
        time.monotonic() + min(300.0, max(0.0, float(raw_budget)))
        if raw_budget
        else None
    )
    _poll_phase("session_census")
    now_ms = int(time.time() * 1000)
    _READ_ERRORS.clear()
    _BINDING_GAPS.clear()
    _SLOW_READS.clear()
    # #13135: the poll's external reads are independent — the session
    # list, the server's active set, and every queue's claimed and
    # handed_off rows — so they run concurrently instead of strictly
    # sequentially; the poll's wall time becomes the slowest single
    # read (each bounded at its transport by _poll_timeout, which
    # caps the named *_READ_TIMEOUT_S at the remaining poll budget)
    # rather than the sum of all of them. The lane-ledger read still
    # waits: it needs the candidate-shaped task ids from every queue.
    # It runs the moment the queue reads land, overlapping any session
    # read still in flight. Results are consumed in the original
    # QUEUES order, so the printed JSON is unchanged in shape and
    # ordering. The _poll_phase markers fire in consumption order in
    # this parallel flow (broker reads, then ledger, then the session
    # census), not submission order.
    with ThreadPoolExecutor(max_workers=2 + 2 * len(QUEUES)) as pool:
        sessions_f = pool.submit(_timed_read, "session list", fetch_sessions)
        active_f = pool.submit(_timed_read, "active session ids", fetch_active_ids)
        row_futures = {
            q: (
                pool.submit(
                    _timed_read, f"queue {q} claimed rows", fetch_claimed_rows, q
                ),
                pool.submit(
                    _timed_read,
                    f"queue {q} handed_off rows",
                    fetch_handed_off_rows,
                    q,
                ),
            )
            for q in QUEUES
        }
        # Fetch every queue's rows first so the lane ledger is read
        # ONCE for the whole poll (#5508): candidate-shaped rows from
        # claimed and handed_off rows alike are decided against the
        # same ledger snapshot.
        _poll_phase("broker_reads")
        per_queue = {}
        shaped_ids = []
        for q in QUEUES:
            rows = row_futures[q][0].result()
            handed_off_rows = row_futures[q][1].result()
            shaped = get_candidates(rows) + get_handed_off_candidates(handed_off_rows)
            per_queue[q] = (rows, handed_off_rows, shaped)
            shaped_ids.extend(r.get("id") for r in shaped)
        _poll_phase("ledger_read")
        bindings = _timed_read("ledger bindings", fetch_ledger_bindings, shaped_ids)
        _poll_phase("snapshot")
        sessions = sessions_f.result()
        _poll_phase("active_sessions")
        # The active set is only meaningful alongside the session
        # list; when the list is unreadable the original code never
        # fetched it, and the cap fails closed either way.
        active_ids = active_f.result() if sessions is not None else None
    session_by_id = {}
    if sessions:
        for s in sessions:
            if isinstance(s, dict) and s.get("id"):
                session_by_id[s["id"]] = s
    out = {"queues": {}, "candidates": [], "stuck_bound": [], "stale_binding": []}

    out["ledger_readable"] = bindings is not None
    for q in QUEUES:
        rows, handed_off_rows, shaped = per_queue[q]
        launchable, stale_rows = apply_ledger_filter(shaped, bindings)
        cands = [_candidate_entry(r, q) for r in launchable]
        stale = [
            _stale_binding_entry(
                r,
                q,
                bindings.get(r.get("id")) if bindings is not None else None,
                bindings is not None,
            )
            for r in stale_rows
        ]
        stuck = [
            _stuck_entry(
                r, q, session_by_id.get((r.get("progress") or {}).get("session_id"))
            )
            for r in get_stuck_bound(rows, session_by_id, active_ids, now_ms)
        ]
        read_errors = queue_read_errors(q)
        out["queues"][q] = {
            "claimed": len(rows),
            "handed_off": len(handed_off_rows),
            "candidates": cands,
            "stuck_bound": stuck,
            "stale_binding": stale,
            # #8042: a queue whose broker read failed is UNKNOWN, not
            # empty — consumers (claimant gate_step) must not conclude
            # "no candidates" from its empty lists.
            "read_ok": not read_errors,
            "read_errors": read_errors,
        }
        out["candidates"].extend(cands)
        out["stuck_bound"].extend(stuck)
        out["stale_binding"].extend(stale)
    out["candidates"].sort(key=lambda c: (c["priority"] is None, c["priority"] or 0))
    out["stuck_bound"].sort(key=lambda c: (c["priority"] is None, c["priority"] or 0))
    out["stale_binding"].sort(key=lambda c: (c["priority"] is None, c["priority"] or 0))
    live, active, room = summarize_cap(sessions, active_ids, now_ms)
    out["live_root_sessions"] = live
    out["active_root_sessions"] = active
    out["cap"] = CAP
    out["concurrency_cap"] = CAP
    out["cap_room"] = room
    # Advisory #1658 comparison reuses the operational census, not a
    # separate read. Non-scheduled active claimant roots are a proxy,
    # NOT verified queue-specific spawns. This does not change CAP,
    # cap_room, candidate discovery or any launch decision. Unknown
    # counts stay unknown rather than manufacturing advisory room.
    out["pilot_cap_comparison"] = {
        "proposed_cap": PILOT_PROPOSED_CAP,
        "observed_active_claimant_roots": active,
        "available_slots": (
            max(0, PILOT_PROPOSED_CAP - active) if active is not None else None
        ),
        "over_cap_by": (
            max(0, active - PILOT_PROPOSED_CAP) if active is not None else None
        ),
    }
    out["queue_bound_active_claimant_roots"] = summarize_queue_bound_roots(
        sessions,
        active_ids,
        now_ms,
        per_queue,
        {q: out["queues"][q]["read_errors"] for q in QUEUES},
        sorted(_BINDING_GAPS, key=lambda gap: (gap["queue"], gap["status"])),
    )
    print(json.dumps(out, indent=1))
    return 0


if __name__ == "__main__":
    # Argument contract (#3352): no command-line arguments; anything given
    # is a usage error before any work runs.
    if len(sys.argv) > 1:
        print(
            f"poll.py: unexpected argument {sys.argv[1]!r}; usage: python3 poll.py",
            file=sys.stderr,
        )
        sys.exit(2)
    sys.exit(main())
