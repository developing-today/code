#!/usr/bin/env python3
"""launch_one.py — per-task launch trigger for the opencode claimant (#8187).

The standing claimant (claimant.py) is a single-shot script fired by an
OpenChamber cron every few minutes: it discovers every candidate and
launches under the fleet cap. It has no per-task trigger, so a handoff
that should launch *now* ("handoff = immediate launch", #8187) waits
for the next fire — and a handoff sink can loop unlaunched.
This tool performs exactly the claimant's launch sequence (prompt.md
step 4) for ONE named task:

    python3 -I launch_one.py --preflight <queue>:<task_id> [...]
    python3 -I launch_one.py --launch <queue>:<task_id>

--preflight is read-only and always allowed: it reports whether the
task is a launch candidate (claimed with a recorded yield, or a
sink row — status "handed_off" (#8234), progress.lane ==
"opencode", no session_id), what blocks it if anything (attempts exhausted, held
labels, cap saturated, mode not live), and the exact steps a launch
would take. It mutates nothing: no claim, no session, no journal.

--launch performs the sequence for that one task, and only when the
mode file (~/.local/state/opencode-claimant/mode, claimant.py's gate)
reads "live":

  1. re-verify the candidate through poll.py's classifiers
     (is_candidate for claimed rows, is_handoff_waiting for sink
     rows — the query logic lives in poll.py, not here);
  2. fail closed on exhausted attempts and on held labels
     (held / user/owned / do-not-merge / do-not-auto-edit, read live
     through `gh`; an unreadable label set is a refusal, not a pass);
  3. check the concurrency cap through claimant.py's cap_step
     (unknown cap room launches nothing);
  4. a sink row (status "handed_off") has no live claim to bind
     against, so collect its claim first with the broker's by-id
     special-case verb
     (`repo-queue claim --task <id> --worker opencode-claimant
     --platform openchamber`; prompt.md reserves the by-id claim for
     one-off revivals, which is exactly what a named per-task launch
     is — the claimant's default no-id `--handoff` collection cannot
     promise the broker picks THIS task). The session then works
     under --worker opencode-claimant, as in claimant.py's sink
     path;
  5. resolve the task's resume hint first (claimant step 4b,
     #16939 gap 2): a requested session that is present, in this
     queue's primary, and idle is continued — never re-created and
     never deleted by this trigger — with requested/actual recorded
     on the launch record; a missing or wrong-worktree session
     follows FDR-0001's recorded fallback (create fresh, record
     why), and an unknown-state or busy session launches nothing.
     Otherwise create the worker session on the OpenCode server
     through claimant.py's verified transport, journal its id to
     inflight.jsonl immediately, and verify its location is the
     queue repo's laptop primary BEFORE binding — a mismatch deletes
     the session, checkpoints launch_failed on the task, and stops;
  6. bind (`repo-queue bind --worker opencode-claimant
     --launched-by opencode-claimant`); a bind failure deletes the
     created session so no orphan is left, and stops;
  7. checkpoint stage "launched" as the claiming worker (the verb
     enforces claim ownership), then send the execution prompt
     through claimant.py's verified _send_prompt (a failed POST is
     reconciled against the session's messages before one resend)
     and verify delivery against a server read-back of the
     session's messages: a send the read-back cannot confirm does
     not read as prompt_ok (#16939 gap 2);
  8. post the agent-note on the issue/PR (non-fatal, as in the
     helper this file replaces).

On success --launch prints the JSON launch record, which carries the
bound session_id, and exits 0. On any failure it prints the record
with the reason and exits non-zero; a session created but not bound
is deleted, while a bound session whose prompt failed is left bound
(supervision owns it — unbinding could double-launch over a worker
that is in fact executing, claimant.py's rule).

The repo-queue binary resolves to ~/.local/bin/repo-queue (the
packaged fleet binary's argv0 alias; the hand-built
~/fleet-brokers/bin tree was retired by the code#5362 cutover), with
an override in the REPO_QUEUE_BIN (or REPO_QUEUE_CMD) env var.

This file supersedes the state-dir helper of the same name
(~/.local/state/opencode-claimant/launch_one.py), which broke when
poll.fetch_claimed was replaced by fetch_claimed_rows /
fetch_handed_off_rows and its REPO_QUEUE path went stale.
"""

import importlib.util
import json
import os
import re
import subprocess
import sys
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


HERE = Path(__file__).resolve().parent


def _load_sibling(name):
    """Load poll.py / claimant.py from this file's own directory, the
    same by-path loading claimant.py uses for poll.py — the sibling
    in THIS checkout, never the primary clone's copy."""
    spec = importlib.util.spec_from_file_location(
        f"launch_one_{name}", HERE / f"{name}.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


poll = _load_sibling("poll")
claimant = _load_sibling("claimant")

STATE_DIR = claimant.STATE_DIR
CLAIMANT_WORKER = "opencode-claimant"

CODE_CHECKOUT = ("developing-today/code", "/home/user/git/code")
REPOS = {
    # The one-queue broker uses the stream name verbatim. Its code stream
    # shares a checkout with the legacy pilot, but not a broker queue key.
    "code": CODE_CHECKOUT,
    "repo-health-code-pilot": CODE_CHECKOUT,
    "repo-health-opencode-pilot": (
        "developing-today-forks/opencode",
        "/home/user/git/opencode",
    ),
    "repo-health-openchamber-pilot": (
        "developing-today-forks/openchamber",
        "/home/user/git/openchamber-fork",
    ),
    "repo-health-nix-pilot": ("dezren39/nix", "/home/user/git/nix"),
}
HARD_STOP = {"held", "user/owned", "do-not-merge", "do-not-auto-edit"}
YIELD_STAGES = ("handed_off", "launch_failed")


def repo_queue_cmd():
    """The repo-queue binary: env override, else the packaged fleet
    binary via its ~/.local/bin/repo-queue argv0 alias."""
    override = os.environ.get("REPO_QUEUE_BIN") or os.environ.get("REPO_QUEUE_CMD")
    if override:
        return override
    return str(HOME_DIR / ".local" / "bin" / "repo-queue")


def log(rec):
    claimant.ensure_state_dir()
    rec = {"at": datetime.now(timezone.utc).isoformat(), **rec}
    with open(STATE_DIR / "fires.jsonl", "a") as f:
        f.write(json.dumps(rec) + "\n")
    print(json.dumps(rec))


def journal(rec):
    claimant.ensure_state_dir()
    with open(STATE_DIR / "inflight.jsonl", "a") as f:
        f.write(
            json.dumps({"at": datetime.now(timezone.utc).isoformat(), **rec}) + "\n"
        )


def queue(*args, timeout=120):
    # #6533: the trigger acts as the claimant, never as the lane whose
    # shell ran it, so an inherited REPO_QUEUE_LANE stays out of every
    # repo-queue call (the client falls back to it for holder checks).
    p = subprocess.run(
        [repo_queue_cmd(), *args],
        capture_output=True,
        text=True,
        timeout=timeout,
        env=claimant._queue_env(),
    )
    return p.returncode, p.stdout, p.stderr


# --- Candidate discovery (delegated to poll.py) ---------------------


def explain_not_candidate(row):
    """Why poll.is_candidate / is_handoff_waiting said no, in words a
    coordinator can act on. Mirrors the classifiers' checks; the
    classifiers themselves stay the verdict. (The stage line speaks
    to the CLAIMED-row classifier — sink rows are not stage-gated
    since #8234/#8192 — but it is harmless context for a sink row
    too: the classifiers, not this text, decide.)"""
    prog = row.get("progress") or {}
    reasons = []
    if prog.get("lane") != "opencode":
        reasons.append(f"progress.lane is {prog.get('lane')!r}, not 'opencode'")
    if prog.get("session_id"):
        reasons.append(f"already bound to session {prog.get('session_id')}")
    if prog.get("stage") not in YIELD_STAGES:
        reasons.append(
            f"stage is {prog.get('stage')!r}, not a recorded yield "
            f"({'/'.join(YIELD_STAGES)})"
        )
    lane_id = row.get("lane_id")
    if lane_id and poll.UUID_LANE.match(str(lane_id)):
        reasons.append(f"claiming lane {lane_id} is an OpenChamber scheduled lane")
    if row.get("status") not in (None, "claimed", "handed_off"):
        reasons.append(f"status is {row.get('status')!r}")
    return reasons or ["not a candidate"]


def find_row(queue_name, task_id):
    """(row, status, candidate, reasons) for one task, read through
    poll.py's broker fetch helpers: claimed rows first, then the
    handoff sink (status 'handed_off'). (None, None, False, [...])
    when the task is in neither set for this queue."""
    for row in poll.fetch_claimed_rows(queue_name):
        if row.get("id") == task_id:
            if poll.is_candidate(row):
                return row, "claimed", True, []
            return row, "claimed", False, explain_not_candidate(row)
    for row in poll.fetch_handed_off_rows(queue_name):
        if row.get("id") == task_id:
            if poll.is_handoff_waiting(row):
                return row, "handed_off", True, []
            return row, "handed_off", False, explain_not_candidate(row)
    return None, None, False, [f"task {task_id} not found in queue {queue_name}"]


# --- Task facts ------------------------------------------------------


def packet_for(row):
    """The task packet: poll.normalize_row lifts the payload column
    to `packet`; the raw broker row carries it as `payload`."""
    packet = row.get("packet")
    if isinstance(packet, dict):
        return packet
    payload = row.get("payload")
    if isinstance(payload, str):
        try:
            payload = json.loads(payload)
        except ValueError:
            payload = None
    return payload if isinstance(payload, dict) else {}


def resume_hint_for(row):
    """The task's resume hint, merged the way poll._candidate_entry
    merges it: the broker row's top-level field first (the rich
    /list projection carries it since the #16939 gap-1 fix), then
    the packet's own field."""
    hint = row.get("resume_session_id")
    if not (isinstance(hint, str) and hint.strip()):
        hint = packet_for(row).get("resume_session_id")
    return hint.strip() if isinstance(hint, str) and hint.strip() else None


def _resume_session_for(row, directory):
    """Resolve the task's resume hint before creating a session —
    claimant.py step 4b (_resume_session_for_task) mirrored for
    this trigger, through claimant's verified session reads.

    The one deliberate difference: the session's worktree is judged
    against THIS launch's target directory (the queue's primary in
    REPOS), not claimant's own PRIMARY_CLONE — the standing
    claimant only ever launches into the code primary, while a
    per-task launch targets the named queue's primary. Verdicts and
    the FDR-0001 fallback vocabulary are claimant's: a missing or
    wrong-worktree session falls back to a fresh create with the
    reason recorded; unknown reads and busy sessions fail closed
    (launch nothing) — neither is proof it is safe to substitute.

    Returns (resume_session_id, requested_session_id, fallback):
    resume_session_id is the session to continue, or None to create
    fresh; requested_session_id is the hint as asked, or None when
    the task carries no hint."""
    requested = resume_hint_for(row)
    if requested is None:
        return None, None, None
    verdict, session = claimant._get_session(requested)
    if verdict == "gone":
        return None, requested, "missing_session"
    if verdict != "ok" or session.get("id") != requested:
        return None, requested, "session_state_unknown"
    location = session.get("location")
    sess_dir = location.get("directory") if isinstance(location, dict) else None
    if not sess_dir or os.path.realpath(sess_dir) != os.path.realpath(directory):
        return None, requested, "worktree_mismatch"
    active_ids = claimant._fetch_active_ids()
    if active_ids is None:
        return None, requested, "session_activity_unknown"
    if requested in active_ids:
        return None, requested, "busy_session"
    return requested, requested, None


def repo_for(row, queue_name):
    repo = packet_for(row).get("repo")
    return repo if isinstance(repo, str) and repo else REPOS[queue_name][0]


def ref_for(row):
    """(kind, number) of the issue/PR anchor, or None: progress
    fields first, then the packet's issue object, then the dedupe
    key's `issue:<n>` / `pr:<n>` suffix."""
    prog = row.get("progress") or {}
    for field in ("issue_number", "issue"):
        v = prog.get(field)
        if isinstance(v, int):
            return ("issue", v)
        if isinstance(v, str) and v.lstrip("#").isdigit():
            return ("issue", int(v.lstrip("#")))
    issue = packet_for(row).get("issue")
    if isinstance(issue, dict) and isinstance(issue.get("number"), int):
        return ("issue", issue["number"])
    m = re.search(r"(issue|pr):(\d+)$", row.get("dedupe_key") or "")
    if m:
        return (m.group(1), int(m.group(2)))
    return None


def hard_stop_reason(repo, ref):
    """None when the anchor carries no hard-stop label; a reason
    string otherwise — including when the label set cannot be read
    (fail closed, claimant.py #7670)."""
    if not ref:
        return None
    kind, num = ref
    # The labels/state/title read runs through the fleet gh
    # sync-view verb (code#10973) over the token rotation, not a
    # raw gh composition.
    cmd = [
        str(claimant.FLEET_CMD),
        "gh",
        "sync-view",
        "--repo",
        repo,
        kind,
        str(num),
    ]
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        if p.returncode != 0:
            return f"label-check-failed:{p.stderr.strip()[:160]}"
        d = json.loads(p.stdout)
    except Exception as e:
        return f"label-check-failed:{e}"
    labels = {l.get("name") for l in d.get("labels") or []}
    hit = sorted(labels & HARD_STOP)
    if hit:
        return "hard-stop:" + ",".join(hit)
    return None


def route_for(row):
    """(provider, model): the recorded route (progress, then packet)
    when it names one, else the Workhorse default — prompt.md's rule,
    never improvised."""
    for source in (row.get("progress") or {}, packet_for(row)):
        r = source.get("route")
        if isinstance(r, str) and "/" in r:
            prov, mdl = r.split("/", 1)
            if prov and mdl:
                return prov, mdl
        if isinstance(r, dict):
            prov = r.get("providerID") or r.get("provider")
            mdl = r.get("id") or r.get("model")
            if prov and mdl:
                return prov, mdl
    return "opencode-route", "workhorse"


# --- Routing policy as config (#1187 criterion 4) ----------------------
#
# .opencode/instructions/routing-policy.md is the policy: Workhorse is
# the default route; the Specialist/Summit class (the #1187 design's
# Frontier tier) is reached only by a fresh launch with the reason
# recorded — "a launch whose reason is not recorded is not a policy
# escalation". ROUTE_TIERS is that policy as data: route leaf -> tier
# class. A leaf missing from the table is "unclassified": recorded as
# such in the ledger entry, never silently read as the default.
ROUTE_TIERS = {
    "workhorse": "workhorse",
    "fast": "fast",
    "specialist": "frontier",
    "summit": "frontier",
    "frontier": "frontier",
}

# Packet/progress keys that carry a recorded escalation reason, read in
# route_for's precedence (progress, then packet).
ESCALATION_REASON_KEYS = ("escalation_reason", "route_reason")


def escalation_reason_for(row):
    """The recorded escalation reason for the row's route, else None:
    a top-level escalation_reason/route_reason string on progress or
    packet, or the reason carried on a dict-shaped route record."""
    for source in (row.get("progress") or {}, packet_for(row)):
        for key in ESCALATION_REASON_KEYS:
            value = source.get(key)
            if isinstance(value, str) and value.strip():
                return value.strip()
        route = source.get("route")
        if isinstance(route, dict):
            for key in ESCALATION_REASON_KEYS + ("reason",):
                value = route.get(key)
                if isinstance(value, str) and value.strip():
                    return value.strip()
    return None


def routing_decision(row):
    """The launch's routing ledger entry (#1187 criterion 4): the
    route route_for picked, its tier class from ROUTE_TIERS, and — for
    a frontier-tier route — the recorded escalation reason, with
    escalation_reason_recorded False when none was recorded (the
    weekly report's flag; null for non-frontier tiers, where no reason
    is owed). Workhorse-first is the observed default because route_for
    falls back to workhorse and this entry makes every deviation from
    it visible in the launch record."""
    prov, mdl = route_for(row)
    tier = ROUTE_TIERS.get(mdl, "unclassified")
    reason = escalation_reason_for(row) if tier == "frontier" else None
    return {
        "route": f"{prov}/{mdl}",
        "tier": tier,
        "escalation_reason": reason,
        "escalation_reason_recorded": (reason is not None)
        if tier == "frontier"
        else None,
    }


def exhausted(row):
    return (row.get("attempts") or 0) >= (row.get("max_attempts") or 0)


# --- Prompt / agent note (the helper's shapes, claimant-safe) --------


def build_prompt(row, ref, repo, directory, sid, worker_id, sender_notes=None):
    prog = claimant._prompt_safe_packet(row.get("progress") or {})
    prov, mdl = route_for(row)
    reftext = f"{ref[0]} #{ref[1]}" if ref else "none recorded"
    rq = repo_queue_cmd()
    notes_section = ""
    if sender_notes:
        notes_section = f"""
SENDER NOTES (from the Muse session that sent this task — follow these)
{sender_notes}
"""
    return f"""You are an OpenCode queue worker launched by the opencode claimant for an already-claimed queue task. Work ONLY this task. Do NOT claim another task and do NOT run `repo-queue claim`.

TASK
- Queue: {row.get("queue") or ""}
- Task id: {row.get("id")}
- Title: {row.get("title")}
- Dedupe key: {row.get("dedupe_key")}
- Issue/PR anchor: {reftext}
- Priority: {row.get("priority")}
- Attempts: {row.get("attempts")}/{row.get("max_attempts")}
- Claiming worker (pass --worker {worker_id} on EVERY repo-queue verb): {worker_id}
- Bound session id (use this exact id in every --execution record): {sid}
- Target repo: {repo}
- Session directory (this session was created here; work here): {directory}
- Route: {prov}/{mdl}

QUEUE CLI
- `repo-queue` is {rq} (also on PATH).
- Heartbeat while you work so the lease stays alive:
  `repo-queue heartbeat {row.get("id")} --worker {worker_id} --progress '{{"note":"..."}}'`
- Record progress:
  `repo-queue checkpoint {row.get("id")} --worker {worker_id} --stage <stage> --progress '<json object>'`
- When a PR is opened, checkpoint its `pr_number` (and `issue_number` if absent) in progress. The claimant re-reads that exact PR before harvesting a finished session; never claim a PR is merged from local state alone.
- Finish with exactly ONE terminal verb, as {worker_id}, carrying the execution record:
  - `repo-queue complete {row.get("id")} --worker {worker_id} --result '<json object>' --execution '{{"lane":"opencode","session_id":"{sid}"}}'`
  - `repo-queue park {row.get("id")} --worker {worker_id} --reason '<text>' --delay-seconds <n> --execution '{{"lane":"opencode","session_id":"{sid}"}}'`
  - `repo-queue fail {row.get("id")} --worker {worker_id} --error '<text>' --reason-class transient|deterministic|blocked --execution '{{"lane":"opencode","session_id":"{sid}"}}'`
  - `repo-queue block {row.get("id")} --worker {worker_id} --reason-class <class> --blocker '<text>'` (block takes no --execution flag)
  Do not leave the task claimed without a terminal record.

RULES
- Revalidate fresh state (GitHub issue/PR, current main, queue task) before acting; the recorded progress below may be stale.
- Respect hard stops: if the issue/PR carries `held`, `user/owned`, `do-not-merge`, or `do-not-auto-edit`, do not edit it; park or block with the reason.
- Follow {repo}'s AGENTS.md. For code changes use a dedicated worktree; never modify the primary clone's working tree. Preserve unrelated dirty/untracked files.
- Build discipline on the laptop: run every heavy cargo build/test through the cargo target broker, so the build uses a leased, pooled target dir instead of a per-worktree one (code#6797): `~/tools/cargo-target-broker exec --repo <short repo name, e.g. code> --profile <test for cargo test/bench, release for --release builds, else dev> -- cargo ...`. Never set CARGO_TARGET_DIR to a per-worktree dir, and never blank RUSTC_WRAPPER (that bypasses the shared sccache every other lane benefits from). `~/tools/fleet-build-lock <command>` is an accepted equivalent wrapper for cargo (it leases from the same broker) and is the wrapper for nix builds.
- Never put a credential value in a prompt, log, PR, issue, or task record.
- The task is already claimed and lane-bound to this session. It must not be claimed again.

{notes_section}RECORDED TASK PROGRESS / PACKET CONTEXT (JSON)
{json.dumps(prog, indent=2, sort_keys=True)}
"""


def note_body(row, ref, sid, url):
    return f"""🤖 **Agent note** · handed off

- **Agent:** opencode claimant (opencode-claimant)
- **Session / ID:** queue task {row.get("id")}; bound session `{sid}`
- **Found via:** queue task handoff on the opencode execution lane
- **Task:** {row.get("title")}
- **Expectation:** the bound worker session works task {row.get("id")} to a terminal queue state and must not claim another task. It revalidates the issue/PR before acting.
- **Links:** {url or "none recorded"}

<!-- agent-note:v1 agent=opencode-claimant state=handed-off task={row.get("id")} session={sid} at={datetime.now(timezone.utc).isoformat()} -->"""


def post_agent_note(row, ref, repo, sid):
    """(ok, error): the launch agent-note on the issue/PR.
    Non-fatal to the launch, as in the helper."""
    url = f"https://github.com/{repo}/{'pull' if ref[0] == 'pr' else 'issues'}/{ref[1]}"
    path = STATE_DIR / f"note-{row.get('id')}.md"
    claimant.ensure_state_dir()
    with open(path, "w") as f:
        f.write(note_body(row, ref, sid, url))
    # The note post runs through the fleet gh sync-comment verb
    # (code#10973) over the token rotation, not a raw gh composition.
    ncmd = [
        str(claimant.FLEET_CMD),
        "gh",
        "sync-comment",
        "--repo",
        repo,
        ref[0],
        str(ref[1]),
        "--body-file",
        str(path),
    ]
    try:
        p = subprocess.run(ncmd, capture_output=True, text=True, timeout=60)
        return p.returncode == 0, (
            None if p.returncode == 0 else p.stderr.strip()[:300]
        )
    except Exception as e:
        return False, str(e)[:300]


# --- The launch sequence ----------------------------------------------


def collect_sink_claim(queue_name, task_id, model_provider=None, model_id=None):
    """Claim THIS sink row (status 'handed_off') by id, as the
    claimant. Returns (claimed_row, None) or (None, error), where
    error is sink_claim_error's category/action/detail record. The
    claim output is the claimed row itself, a {"task": row}
    wrapper, or {"task": null} when the broker would not hand it
    over; only a row whose id is the requested task counts.
    #8176: when the caller names the route the session for this
    task will be created under, the claim carries it as the
    claim-model stamp."""
    argv = [
        "claim",
        "--queue",
        queue_name,
        "--worker",
        CLAIMANT_WORKER,
        "--platform",
        "openchamber",
        "--task",
        str(task_id),
    ]
    if model_provider and model_id:
        argv += ["--model-provider", model_provider, "--model-id", model_id]
    try:
        rc, out, err = queue(*argv)
    except subprocess.TimeoutExpired:
        return None, sink_claim_error("timeout", task_id, "")
    except OSError as e:
        return None, sink_claim_error("spawn_error", task_id, str(e))
    except Exception as e:
        return None, sink_claim_error("unexpected_error", task_id, str(e))
    data = None
    category = None
    if out.strip():
        try:
            data = json.loads(out)
        except ValueError:
            category = "invalid_json" if rc == 0 else "cli_nonzero"
    if category is None:
        row, category = claimant._classify_claim_body(data, rc)
        if row is not None and row.get("id") != task_id:
            row, category = None, "different_row"
        if row is not None and rc != 0:
            row, category = None, "cli_nonzero"
        if row is not None:
            return row, None
    return None, sink_claim_error(category, task_id, err.strip() or out.strip())


def sink_claim_error(category, task_id, detail):
    """A by-id sink claim failure a coordinator can act on (#6533): a
    fixed category, the action that category calls for, and the CLI's
    own words (this trigger runs by hand, so its stderr is the
    evidence; the scheduled fire log keeps the category only)."""
    return {
        "category": category,
        "action": claimant.SINK_CLAIM_ACTIONS.get(
            category, claimant.SINK_CLAIM_ACTIONS["unexpected_error"]
        ),
        "detail": f"by-id claim did not return task {task_id}: {detail[:300]}",
    }


def launch(queue_name, task_id):
    mode = claimant.read_mode()
    if mode != "live":
        return {
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "reason": f"mode_not_live: mode file reads {mode!r}; "
            f"--launch requires 'live' (preflight is read-only)",
        }

    row, status, candidate, reasons = find_row(queue_name, task_id)
    if row is None or not candidate:
        return {
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "reason": "not_a_candidate",
            "detail": reasons,
        }
    if exhausted(row):
        return {
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "reason": "attempts_exhausted",
            "attempts": f"{row.get('attempts')}/{row.get('max_attempts')}",
        }

    repo = repo_for(row, queue_name)
    directory = REPOS[queue_name][1]
    ref = ref_for(row)
    hs = hard_stop_reason(repo, ref)
    if hs:
        return {"task": task_id, "queue": queue_name, "ok": False, "reason": hs}

    cap_room = claimant.cap_step()
    if cap_room == -1:
        claimant.fire_opencode_working_hook(
            "lane-launch",
            f"launch_one {queue_name}:{task_id} could not read OpenCode sessions",
        )
        return {
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "reason": "cap_unknown: session count unreadable; launching nothing",
        }
    if cap_room <= 0:
        return {
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "reason": "cap_saturated",
            "cap_room": cap_room,
        }

    worker_id = row.get("worker_id")
    if status == "handed_off":
        # No live claim exists to bind/checkpoint against: collect
        # this task's claim first. The successful by-id claim is the
        # broker's own verification that the row is a sink row
        # (status 'handed_off', recorded opencode handoff); the
        # session then works as the claimant, exactly as in
        # claimant.py's sink path.
        # #8176: stamp the by-id claim with the route the session
        # created below will run under (route_for on the row in
        # hand — the same route the create uses).
        claim_prov, claim_mdl = route_for(row)
        claimed, claim_err = collect_sink_claim(
            queue_name, task_id, claim_prov, claim_mdl
        )
        if claimed is None:
            return {
                "task": task_id,
                "queue": queue_name,
                "ok": False,
                "reason": "sink_claim_failed",
                **claim_err,
            }
        worker_id = CLAIMANT_WORKER
    else:
        # Re-verify immediately before creating anything (claimant
        # step 4a): a state change means someone else owns it now.
        row2, _s2, cand2, reasons2 = find_row(queue_name, task_id)
        if row2 is None or not cand2:
            return {
                "task": task_id,
                "queue": queue_name,
                "ok": False,
                "reason": "task_state_changed",
                "detail": reasons2,
            }
        row = row2

    # RESUME (claimant step 4b, #16939 gap 2): resolve the task's
    # resume hint before creating anything. Fail-closed verdicts
    # (unknown state, unknown activity, busy) launch nothing — a
    # substitution under those reads is exactly the silent swap
    # #9178 §1 prohibits; recorded fallbacks (missing, wrong
    # worktree) create fresh below and carry their reason onto the
    # launch record.
    resume_sid, requested_sid, resume_fallback = _resume_session_for(row, directory)
    if resume_fallback in (
        "session_state_unknown",
        "session_activity_unknown",
        "busy_session",
    ):
        rec = {
            "kind": "launch_one",
            "task": task_id,
            "queue": queue_name,
            "ok": False,
            "phase": "resume",
            "reason": resume_fallback,
            "requested_session_id": requested_sid,
            "resume_fallback": resume_fallback,
        }
        log(rec)
        return {"task": task_id, "queue": queue_name, **rec}

    prov, mdl = route_for(row)
    title = (
        f"queue task {task_id}"
        + (f" · {ref[0]} #{ref[1]}" if ref else "")
        + f" · {str(row.get('title'))[:70]}"
    )
    body = {
        "title": title,
        "location": {"directory": directory},
        "model": {"id": mdl, "providerID": prov},
        "agent": "build",
    }

    if resume_sid is not None:
        # RESUMED — the requested session predates this launch: no
        # create, no location re-verification (the resolver already
        # judged its worktree against this queue's primary), and it
        # is never deleted by this trigger (claimant step 4b's rule).
        sid = resume_sid
        journal(
            {
                "task": task_id,
                "queue": queue_name,
                "session_id": sid,
                "phase": "resumed",
                "requested_session_id": requested_sid,
            }
        )
    else:
        # CREATE — through claimant.py's verified transport.
        status_code, payload = claimant._server_request(
            "POST", "/api/session", body=body, timeout=15
        )
        if not claimant._is_2xx(status_code):
            rec = {
                "kind": "launch_one",
                "task": task_id,
                "ok": False,
                "phase": "create",
                "error": f"session creation failed: http status "
                f"{status_code if status_code is not None else 'unknown'}",
            }
            log(rec)
            return {"task": task_id, "queue": queue_name, **rec}
        sess = claimant._unwrap_envelope(payload)
        sid = sess.get("id") if isinstance(sess, dict) else None
        if not sid:
            rec = {
                "kind": "launch_one",
                "task": task_id,
                "ok": False,
                "phase": "create",
                "error": "no session id in create response",
            }
            log(rec)
            return {"task": task_id, "queue": queue_name, **rec}
        journal(
            {
                "task": task_id,
                "queue": queue_name,
                "session_id": sid,
                "phase": "created",
            }
        )

        # VERIFY LOCATION before binding.
        loc = (sess or {}).get("location") or {}
        got = loc.get("directory")
        if not got or os.path.realpath(got) != os.path.realpath(directory):
            deleted = claimant._delete_session(sid)
            args = [
                "checkpoint",
                str(task_id),
                "--worker",
                worker_id,
                "--stage",
                "launch_failed",
                "--progress",
                json.dumps(
                    {
                        "lane": "opencode",
                        "launched_by": "opencode-claimant",
                        "launch_failed": "location_mismatch",
                        "requested_directory": directory,
                        "created_directory": got,
                        "session_id": None,
                        "launch_failed_session_id": sid,
                    }
                ),
            ]
            rc, _out, err = queue(*args)
            rec = {
                "kind": "launch_one",
                "task": task_id,
                "session": sid,
                "ok": False,
                "phase": "location",
                "requested": directory,
                "got": got,
                "session_cleanup": "deleted" if deleted else "delete_unverified",
                "checkpoint_rc": rc,
                "checkpoint_err": err.strip()[:200],
            }
            log(rec)
            return {"task": task_id, "queue": queue_name, **rec}

    # BIND — a failure deletes the created session: no orphan.
    rc, _out, err = queue(
        "bind",
        str(task_id),
        "--worker",
        CLAIMANT_WORKER,
        "--session-id",
        sid,
        "--launched-by",
        CLAIMANT_WORKER,
    )
    if rc != 0:
        # A session created here is deleted on a bind refusal: no
        # orphan. A resumed session predates this bind attempt and
        # is user data; never delete it (claimant step 4b's rule).
        deleted = claimant._delete_session(sid) if resume_sid is None else False
        rec = {
            "kind": "launch_one",
            "task": task_id,
            "session": sid,
            "ok": False,
            "phase": "bind",
            "error": err.strip()[:300],
            "session_cleanup": (
                "resumed_session_kept"
                if resume_sid is not None
                else "deleted"
                if deleted
                else "delete_unverified"
            ),
        }
        log(rec)
        return {"task": task_id, "queue": queue_name, **rec}
    journal({"task": task_id, "queue": queue_name, "session_id": sid, "phase": "bound"})

    # CHECKPOINT launched, as the claiming worker (ownership).
    rc2, _o2, err2 = queue(
        "checkpoint",
        str(task_id),
        "--worker",
        worker_id,
        "--stage",
        "launched",
        "--progress",
        json.dumps(
            {
                "lane": "opencode",
                "session_id": sid,
                "launched_by": "opencode-claimant",
                **(
                    {"requested_session_id": requested_sid}
                    if requested_sid is not None
                    else {}
                ),
                **(
                    {"resume_fallback": resume_fallback}
                    if resume_fallback is not None
                    else {}
                ),
            }
        ),
    )

    # PROMPT — verified send with reconcile-before-resend inside
    # claimant._send_prompt. A bound session that cannot be prompted
    # stays bound (supervision owns it); the launch reports failure.
    prompt = build_prompt(row, ref, repo, directory, sid, worker_id)
    prompt_send_ok = claimant._send_prompt(sid, prompt)
    # VERIFY DELIVERY against a server read-back (#16939 gap 2): a
    # 2xx prompt POST is not proof the prompt landed — the live
    # evidence run recorded prompt_ok while three server read-backs
    # of the fresh session returned an empty message list. The
    # record's prompt_ok is the verified verdict: the send reported
    # ok AND a read-back shows the landed prompt. An unreadable
    # read-back confirms nothing (claimant's unknown-is-not-empty
    # rule, applied to success claims too).
    readback = claimant._get_messages(sid) if prompt_send_ok else None
    prompt_readback_messages = len(readback) if readback is not None else None
    prompt_ok = bool(prompt_send_ok and prompt_readback_messages)

    # AGENT NOTE (non-fatal).
    note_ok, note_err = (None, None)
    if ref:
        note_ok, note_err = post_agent_note(row, ref, repo, sid)

    rec = {
        "kind": "launch_one",
        "task": task_id,
        "queue": queue_name,
        "session_id": sid,
        "session": sid,
        "repo": repo,
        "directory": directory,
        "route": f"{prov}/{mdl}",
        "routing": routing_decision(row),
        "worker_id": worker_id,
        "source_status": status,
        "ok": prompt_ok,
        "checkpoint_rc": rc2,
        "checkpoint_err": err2.strip()[:200] if rc2 != 0 else None,
        "prompt_ok": prompt_ok,
        "prompt_send_ok": prompt_send_ok,
        "prompt_readback_messages": prompt_readback_messages,
        "note_ok": note_ok,
        "note_error": note_err,
        "ref": ref,
        "title": row.get("title"),
    }
    if requested_sid is not None:
        rec["requested_session_id"] = requested_sid
    if resume_fallback is not None:
        rec["resume_fallback"] = resume_fallback
    log(rec)
    journal(
        {
            "task": task_id,
            "queue": queue_name,
            "session_id": sid,
            "phase": "prompted",
            "prompt_ok": prompt_ok,
        }
    )
    if not prompt_ok:
        if not prompt_send_ok:
            reason = "prompt_failed: binding stands; supervision owns the bound session"
        else:
            reason = (
                "prompt_unverified: the send reported ok but the "
                "server read-back does not confirm a landed prompt; "
                "binding stands; supervision owns the bound session"
            )
        rec = {**rec, "reason": reason}
    return rec


# --- Preflight (read-only) ---------------------------------------------


def would_steps(queue_name, row, status, worker_id):
    directory = REPOS[queue_name][1]
    prov, mdl = route_for(row)
    steps = []
    if status == "handed_off":
        steps.append(
            f"collect the sink row's claim by id: repo-queue claim "
            f"--queue {queue_name} --worker {CLAIMANT_WORKER} "
            f"--platform openchamber --task {row.get('id')}"
        )
    hint = resume_hint_for(row)
    if hint:
        steps.append(
            f"resume: continue requested session {hint} if it is present "
            f"in {directory} and idle (claimant step 4b); a missing or "
            f"wrong-worktree session records its FDR-0001 fallback and a "
            f"fresh session is created; an unknown-state or busy session "
            f"launches nothing"
        )
    steps += [
        f"create an OpenCode session in {directory} (route {prov}/{mdl}, agent build)",
        "verify the created session's location.directory equals that primary; "
        "on mismatch delete it, checkpoint launch_failed, stop",
        f"bind it: repo-queue bind {row.get('id')} --worker {CLAIMANT_WORKER} "
        f"--session-id <new session> --launched-by {CLAIMANT_WORKER} "
        f"(a bind failure deletes the created session)",
        f"checkpoint stage launched as --worker {worker_id}",
        "send the execution prompt (verified; reconcile before one resend)",
        "post the agent-note on the issue/PR",
    ]
    return steps


def preflight(queue_name, task_id):
    row, status, candidate, reasons = find_row(queue_name, task_id)
    if row is None:
        return {
            "task": task_id,
            "queue": queue_name,
            "candidate": False,
            "ok": False,
            "reasons": reasons,
            "blockers": reasons,
            "would": [],
        }
    repo = repo_for(row, queue_name)
    ref = ref_for(row)
    blockers = list(reasons)
    exh = exhausted(row)
    if candidate and exh:
        blockers.append(
            f"attempts exhausted ({row.get('attempts')}/{row.get('max_attempts')})"
        )
    hs = hard_stop_reason(repo, ref) if candidate and not exh else None
    if hs:
        blockers.append(hs)
    cap_room = claimant.cap_step()
    if cap_room == -1:
        blockers.append("cap_unknown: session count unreadable; a launch would refuse")
    elif cap_room <= 0:
        blockers.append(f"cap_saturated: cap_room={cap_room}")
    mode = claimant.read_mode()
    if mode != "live":
        blockers.append(
            f"mode_not_live: mode file reads {mode!r}; --launch would refuse"
        )
    worker_id = row.get("worker_id") or (
        CLAIMANT_WORKER if status == "handed_off" else None
    )
    return {
        "task": task_id,
        "queue": queue_name,
        "candidate": candidate,
        "ok": candidate and not blockers,
        "status": status,
        "stage": (row.get("progress") or {}).get("stage"),
        "title": row.get("title"),
        "worker": worker_id,
        "attempts": f"{row.get('attempts')}/{row.get('max_attempts')}",
        "exhausted": exh,
        "ref": ref,
        "resume_session_id": resume_hint_for(row),
        "hard_stop": hs,
        "repo": repo,
        "directory": REPOS[queue_name][1],
        "route": route_for(row),
        "routing": routing_decision(row),
        "cap_room": cap_room if cap_room != -1 else None,
        "mode": mode,
        "blockers": blockers,
        "would": would_steps(queue_name, row, status, worker_id) if candidate else [],
    }


# --- CLI -----------------------------------------------------------------


def parse_spec(spec):
    queue_name, sep, task_text = spec.partition(":")
    if not sep or queue_name not in REPOS or not task_text.isdigit():
        raise ValueError(
            f"bad spec {spec!r}: expected <queue>:<task_id> with queue in "
            f"{sorted(REPOS)}"
        )
    return queue_name, int(task_text)


def main(argv):
    # #6533: every repo-queue child, including the claimant helpers
    # this trigger reuses, acts as the claimant, not an inherited lane.
    claimant._drop_inherited_lane()
    if len(argv) >= 2 and argv[1] in ("--help", "-h", "help"):
        print(__doc__)
        return 0
    if len(argv) < 3 or argv[1] not in ("--preflight", "--launch"):
        print(__doc__)
        return 2
    mode = argv[1]
    try:
        specs = [parse_spec(s) for s in argv[2:]]
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2
    if mode == "--launch" and len(specs) != 1:
        print(
            "error: --launch takes exactly one <queue>:<task_id> "
            "(this is the per-task trigger)",
            file=sys.stderr,
        )
        return 2
    if mode == "--preflight":
        out = [preflight(q, t) for q, t in specs]
        print(json.dumps(out, indent=1))
        return 0
    rec = launch(specs[0][0], specs[0][1])
    print(json.dumps(rec, indent=1))
    if rec.get("ok"):
        print(f"session_id: {rec.get('session_id')}")
        return 0
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
