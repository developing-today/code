#!/usr/bin/env python3
"""Tests for launch_one.py, the per-task claimant launch trigger (#8187).

Run:  python3 -m unittest pm-stack/opencode-claimant/test_launch_one.py

Everything external is stubbed at launch_one's own seams: poll.py's
broker fetches serve fixture rows, claimant.py's cap/mode/transport
functions are patched on the module objects launch_one loaded, the
repo-queue CLI is launch_one.queue, and `gh` is reached only through
launch_one.hard_stop_reason / post_agent_note, also patched where a
launch is exercised. No server, broker, or GitHub is touched.

Covered:
- repo-queue resolution: ~/.local/bin/repo-queue by default (never
  the retired ~/fleet-brokers/bin tree), env override wins;
- candidate discovery delegates to poll.py: claimed handed_off rows
  and sink rows (status "handed_off", #8234) are candidates; bound,
  unyielded, and OpenChamber-lane rows are not, with the reason
  named;
- preflight is read-only in effect: it reports candidate, blockers
  (exhausted, held labels, cap, mode) and the would-steps, and a
  sink candidate's steps start with the by-id claim;
- --launch refuses in shadow mode, on a saturated/unknown cap, and
  on held labels — before creating any session;
- a claimed candidate launches end to end: create (location
  verified) → bind → checkpoint as the claiming worker → prompt,
  and the record carries the bound session id;
- a bind failure deletes the created session (no orphan);
- a location mismatch deletes the session and checkpoints
  launch_failed instead of binding;
- a sink candidate whose by-id claim fails launches nothing;
- resume (#16939 gap 2): a hinted candidate whose requested
  session is present, in the queue's primary, and idle is
  continued (no create; bind + prompt carry the requested id;
  requested == actual on the record); a missing or wrong-worktree
  session falls back to a fresh create with the FDR-0001 reason
  recorded; an unknown-state or busy session launches nothing;
  a bind refusal never deletes a resumed session;
- prompt verification (#16939 gap 2): prompt_ok requires a server
  read-back showing the landed prompt — a send that reports ok
  with an empty or unreadable read-back reads prompt_unverified.
"""

import contextlib
import importlib.util
import io
import json
import os
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

_spec = importlib.util.spec_from_file_location(
    "launch_one", Path(__file__).resolve().parent / "launch_one.py"
)
launch_one = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(launch_one)

poll = launch_one.poll
claimant = launch_one.claimant
QUEUE = "repo-health-code-pilot"
PRIMARY = "/home/user/git/code"


def claimed_row(**over):
    row = {
        "id": 777,
        "queue": QUEUE,
        "status": "claimed",
        "title": "Fix the thing",
        "dedupe_key": "repo-health:v1:fix:developing-today/code:issue:4242",
        "priority": 10,
        "attempts": 1,
        "max_attempts": 5,
        "worker_id": "repo-worker-code",
        "lane_id": "code-a",
        "progress": {"lane": "opencode", "stage": "handed_off"},
        "payload": {"repo": "developing-today/code", "issue": {"number": 4242}},
    }
    row.update(over)
    return row


def sink_row(**over):
    row = claimed_row(status="handed_off", worker_id=None)
    row.update(over)
    return row


def serve(claimed=(), sink=(), queue_name=QUEUE):
    """Patch poll's broker fetches to serve the fixture rows."""

    def fetch_claimed(queue):
        return list(claimed) if queue == queue_name else []

    def fetch_handed_off(queue):
        return list(sink) if queue == queue_name else []

    return patch.multiple(
        poll, fetch_claimed_rows=fetch_claimed, fetch_handed_off_rows=fetch_handed_off
    )


def live_and_room(room=3):
    return patch.multiple(claimant, read_mode=lambda: "live", cap_step=lambda: room)


class TestRepoQueueResolution(unittest.TestCase):
    def test_default_is_local_bin_never_fleet_brokers(self):
        with patch.dict(os.environ, {}, clear=True):
            cmd = launch_one.repo_queue_cmd()
        self.assertEqual(cmd, str(Path.home() / ".local" / "bin" / "repo-queue"))
        self.assertNotIn("fleet-brokers", cmd)

    def test_env_override_wins(self):
        with patch.dict(os.environ, {"REPO_QUEUE_BIN": "/tmp/rq-test"}):
            self.assertEqual(launch_one.repo_queue_cmd(), "/tmp/rq-test")


class TestFindRow(unittest.TestCase):
    def test_claimed_handed_off_is_candidate(self):
        with serve(claimed=[claimed_row()]):
            row, status, cand, reasons = launch_one.find_row(QUEUE, 777)
        self.assertTrue(cand)
        self.assertEqual(status, "claimed")
        self.assertEqual(reasons, [])

    def test_sink_handoff_is_candidate(self):
        with serve(sink=[sink_row()]):
            row, status, cand, reasons = launch_one.find_row(QUEUE, 777)
        self.assertTrue(cand)
        self.assertEqual(status, "handed_off")

    def test_bound_row_is_not_candidate_and_says_why(self):
        row = claimed_row(
            progress={
                "lane": "opencode",
                "stage": "handed_off",
                "session_id": "ses_bound",
            }
        )
        with serve(claimed=[row]):
            _r, _s, cand, reasons = launch_one.find_row(QUEUE, 777)
        self.assertFalse(cand)
        self.assertTrue(any("already bound" in r for r in reasons))

    def test_unyielded_row_is_not_candidate(self):
        row = claimed_row(progress={"lane": "opencode", "stage": "verified"})
        with serve(claimed=[row]):
            _r, _s, cand, reasons = launch_one.find_row(QUEUE, 777)
        self.assertFalse(cand)
        self.assertTrue(any("stage" in r for r in reasons))

    def test_openchamber_lane_row_is_not_candidate(self):
        row = claimed_row(lane_id="8ac61616-3815-4e7b-b33d-840a3829154a")
        with serve(claimed=[row]):
            _r, _s, cand, reasons = launch_one.find_row(QUEUE, 777)
        self.assertFalse(cand)
        self.assertTrue(any("OpenChamber" in r for r in reasons))

    def test_genuine_wait_park_is_not_candidate(self):
        # A genuine wait park (status 'parked') is never a sink
        # candidate — even served through the sink fetch, the
        # status gate in is_handoff_waiting refuses it (#8234).
        row = sink_row(
            status="parked", progress={"lane": "opencode", "stage": "awaiting_ci"}
        )
        with serve(sink=[row]):
            _r, _s, cand, _reasons = launch_one.find_row(QUEUE, 777)
        self.assertFalse(cand)

    def test_missing_task(self):
        with serve():
            row, status, cand, reasons = launch_one.find_row(QUEUE, 999)
        self.assertIsNone(row)
        self.assertFalse(cand)


class TestPreflight(unittest.TestCase):
    def test_sink_candidate_reports_would_steps(self):
        with (
            serve(sink=[sink_row()]),
            live_and_room(2),
            patch.object(launch_one, "hard_stop_reason", return_value=None),
        ):
            out = launch_one.preflight(QUEUE, 777)
        self.assertTrue(out["candidate"])
        self.assertTrue(out["ok"])
        self.assertEqual(out["cap_room"], 2)
        self.assertIn("--task 777", out["would"][0])
        self.assertTrue(any("bind" in step for step in out["would"]))

    def test_cap_saturated_blocks(self):
        with (
            serve(claimed=[claimed_row()]),
            live_and_room(0),
            patch.object(launch_one, "hard_stop_reason", return_value=None),
        ):
            out = launch_one.preflight(QUEUE, 777)
        self.assertTrue(out["candidate"])
        self.assertFalse(out["ok"])
        self.assertTrue(any("cap_saturated" in b for b in out["blockers"]))

    def test_held_label_blocks(self):
        with (
            serve(claimed=[claimed_row()]),
            live_and_room(2),
            patch.object(launch_one, "hard_stop_reason", return_value="hard-stop:held"),
        ):
            out = launch_one.preflight(QUEUE, 777)
        self.assertFalse(out["ok"])
        self.assertEqual(out["hard_stop"], "hard-stop:held")

    def test_not_candidate(self):
        with serve(), live_and_room(2):
            out = launch_one.preflight(QUEUE, 999)
        self.assertFalse(out["candidate"])
        self.assertFalse(out["ok"])
        self.assertEqual(out["would"], [])


class FakeQueue:
    """launch_one.queue stand-in dispatching on the verb."""

    def __init__(self, bind_rc=0, claim_row=None, claim_rc=0):
        self.calls = []
        self.bind_rc = bind_rc
        self.claim_row = claim_row
        self.claim_rc = claim_rc

    def __call__(self, *args, timeout=120):
        self.calls.append(args)
        verb = args[0]
        if verb == "bind":
            return self.bind_rc, "", "bind boom" if self.bind_rc else ""
        if verb == "claim":
            out = (
                json.dumps(self.claim_row)
                if self.claim_row is not None
                else '{"task": null}'
            )
            return self.claim_rc, out, ""
        return 0, "", ""

    def verbs(self):
        return [c[0] for c in self.calls]


def fake_server(
    create_directory=PRIMARY,
    prompt_ok=True,
    get_session=None,
    active_ids=(),
    readback="landed",
):
    """Patch claimant's transport seams on the loaded module.

    get_session: claimant._get_session stand-in for resume tests
    (default: every id is gone). readback: what _get_messages
    reports after a prompt send — "landed" (one message), "empty"
    (a confirmed empty list), or "unreadable" (None)."""
    deleted = []

    def server_request(method, path, body=None, timeout=5):
        if method == "POST" and path == "/api/session":
            return 201, {"id": "ses_new1", "location": {"directory": create_directory}}
        raise AssertionError(f"unexpected server call {method} {path}")

    def delete_session(sid):
        deleted.append(sid)
        return True

    def get_messages(sid):
        if readback == "landed":
            return [{"id": "m1"}]
        if readback == "empty":
            return []
        return None

    patches = patch.multiple(
        claimant,
        _server_request=server_request,
        _delete_session=delete_session,
        _send_prompt=lambda sid, prompt: prompt_ok,
        _get_session=get_session or (lambda sid: ("gone", None)),
        _fetch_active_ids=lambda: set(active_ids),
        _get_messages=get_messages,
    )
    return patches, deleted


def no_journal():
    return patch.multiple(launch_one, log=lambda rec: None, journal=lambda rec: None)


class TestLaunch(unittest.TestCase):
    def run_launch(
        self,
        *,
        rows_kw,
        fq,
        server_kw=None,
        room=3,
        mode="live",
        hs=None,
        queue_name=QUEUE,
    ):
        server_patches, deleted = fake_server(**(server_kw or {}))
        with (
            serve(**rows_kw, queue_name=queue_name),
            patch.object(claimant, "read_mode", return_value=mode),
            patch.object(claimant, "cap_step", return_value=room),
            patch.object(launch_one, "hard_stop_reason", return_value=hs),
            patch.object(launch_one, "queue", fq),
            patch.object(launch_one, "post_agent_note", return_value=(True, None)),
            server_patches,
            no_journal(),
        ):
            rec = launch_one.launch(queue_name, 777)
        return rec, deleted

    def test_claimed_candidate_launches_end_to_end(self):
        fq = FakeQueue()
        rec, deleted = self.run_launch(rows_kw={"claimed": [claimed_row()]}, fq=fq)
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["session_id"], "ses_new1")
        self.assertEqual(deleted, [])
        self.assertEqual(fq.verbs(), ["bind", "checkpoint"])
        bind = fq.calls[0]
        self.assertIn("ses_new1", bind)
        self.assertIn("opencode-claimant", bind)
        checkpoint = fq.calls[1]
        self.assertIn("repo-worker-code", checkpoint)  # claiming worker owns it
        self.assertIn("launched", checkpoint)

    def test_shadow_mode_refuses_before_any_mutation(self):
        fq = FakeQueue()
        rec, _d = self.run_launch(
            rows_kw={"claimed": [claimed_row()]}, fq=fq, mode="shadow"
        )
        self.assertFalse(rec["ok"])
        self.assertIn("mode_not_live", rec["reason"])
        self.assertEqual(fq.calls, [])

    def test_cap_saturated_refuses(self):
        fq = FakeQueue()
        rec, _d = self.run_launch(rows_kw={"claimed": [claimed_row()]}, fq=fq, room=0)
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["reason"], "cap_saturated")
        self.assertEqual(fq.calls, [])

    def test_cap_unknown_refuses(self):
        fq = FakeQueue()
        rec, _d = self.run_launch(rows_kw={"claimed": [claimed_row()]}, fq=fq, room=-1)
        self.assertFalse(rec["ok"])
        self.assertIn("cap_unknown", rec["reason"])

    def test_held_label_refuses(self):
        fq = FakeQueue()
        rec, _d = self.run_launch(
            rows_kw={"claimed": [claimed_row()]}, fq=fq, hs="hard-stop:do-not-merge"
        )
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["reason"], "hard-stop:do-not-merge")
        self.assertEqual(fq.calls, [])

    def test_bind_failure_deletes_the_created_session(self):
        fq = FakeQueue(bind_rc=1)
        rec, deleted = self.run_launch(rows_kw={"claimed": [claimed_row()]}, fq=fq)
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["phase"], "bind")
        self.assertEqual(deleted, ["ses_new1"])
        self.assertEqual(rec["session_cleanup"], "deleted")

    def test_location_mismatch_deletes_and_checkpoints_launch_failed(self):
        fq = FakeQueue()
        rec, deleted = self.run_launch(
            rows_kw={"claimed": [claimed_row()]},
            fq=fq,
            server_kw={"create_directory": "/home/user"},
        )
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["phase"], "location")
        self.assertEqual(deleted, ["ses_new1"])
        self.assertNotIn("bind", fq.verbs())
        checkpoint = fq.calls[0]
        self.assertIn("launch_failed", checkpoint)

    def test_prompt_failure_reports_failure_but_keeps_the_binding(self):
        fq = FakeQueue()
        rec, deleted = self.run_launch(
            rows_kw={"claimed": [claimed_row()]}, fq=fq, server_kw={"prompt_ok": False}
        )
        self.assertFalse(rec["ok"])
        self.assertIn("prompt_failed", rec["reason"])
        self.assertEqual(deleted, [])  # bound session is supervision's, not deleted

    def test_sink_candidate_claims_by_id_then_launches(self):
        fq = FakeQueue(
            claim_row={"task": {"id": 777, "worker_id": "opencode-claimant"}}
        )
        rec, _d = self.run_launch(rows_kw={"sink": [sink_row()]}, fq=fq)
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(fq.verbs(), ["claim", "bind", "checkpoint"])
        claim = fq.calls[0]
        self.assertIn("--task", claim)
        self.assertIn("777", claim)
        self.assertIn("openchamber", claim)
        # #8176: the by-id claim stamps the route the session is
        # created under (this row names no model — the default
        # route).
        self.assertEqual(claim[claim.index("--model-provider") + 1], "opencode-route")
        self.assertEqual(claim[claim.index("--model-id") + 1], "workhorse")
        checkpoint = fq.calls[2]
        self.assertIn("opencode-claimant", checkpoint)

    def test_one_queue_code_launch_preserves_stream_and_summit_route(self):
        row = sink_row(queue="code")
        row["payload"]["route"] = "opencode-route/summit"
        fq = FakeQueue(
            claim_row={"task": {"id": 777, "worker_id": "opencode-claimant"}}
        )
        rec, _ = self.run_launch(rows_kw={"sink": [row]}, fq=fq, queue_name="code")
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(fq.verbs(), ["claim", "bind", "checkpoint"])
        claim = fq.calls[0]
        self.assertEqual(claim[claim.index("--queue") + 1], "code")
        self.assertEqual(claim[claim.index("--model-id") + 1], "summit")

    def test_launch_record_carries_routing_ledger_entry(self):
        # #1187 criterion 4: the launch record itself is the routing
        # ledger — a frontier launch with no recorded reason is
        # flagged in the record the babysitter report reads.
        row = sink_row(queue="code")
        row["payload"]["route"] = "opencode-route/summit"
        fq = FakeQueue(
            claim_row={"task": {"id": 777, "worker_id": "opencode-claimant"}}
        )
        rec, _ = self.run_launch(rows_kw={"sink": [row]}, fq=fq, queue_name="code")
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["routing"]["tier"], "frontier")
        self.assertFalse(rec["routing"]["escalation_reason_recorded"])
        rec2, _d2 = self.run_launch(
            rows_kw={"claimed": [claimed_row()]}, fq=FakeQueue()
        )
        self.assertEqual(rec2["routing"]["tier"], "workhorse")

    def test_sink_claim_failure_launches_nothing(self):
        fq = FakeQueue(claim_row=None, claim_rc=1)
        rec, deleted = self.run_launch(rows_kw={"sink": [sink_row()]}, fq=fq)
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["reason"], "sink_claim_failed")
        self.assertEqual(fq.verbs(), ["claim"])
        self.assertEqual(deleted, [])

    def test_sink_claim_failures_name_category_and_action(self):
        # #6533: a refused by-id claim reports which failure it was and
        # what to check, not a bare sink_claim_failed.
        cases = (
            (FakeQueue(claim_row=None, claim_rc=5), "no_match"),
            (FakeQueue(claim_row=None, claim_rc=1), "cli_nonzero"),
            (FakeQueue(claim_row={"id": 999}, claim_rc=0), "different_row"),
            (FakeQueue(claim_row={"id": 777}, claim_rc=1), "cli_nonzero"),
        )
        for fq, category in cases:
            with self.subTest(category=category):
                rec, deleted = self.run_launch(rows_kw={"sink": [sink_row()]}, fq=fq)
                self.assertFalse(rec["ok"])
                self.assertEqual(rec["reason"], "sink_claim_failed")
                self.assertEqual(rec["category"], category)
                self.assertEqual(
                    rec["action"], launch_one.claimant.SINK_CLAIM_ACTIONS[category]
                )
                self.assertIn("777", rec["detail"])
                self.assertEqual(fq.verbs(), ["claim"])
                self.assertEqual(deleted, [])

    def test_queue_calls_never_carry_an_inherited_lane(self):
        seen = []

        def fake_run(cmd, **kwargs):
            seen.append(kwargs.get("env"))
            return subprocess.CompletedProcess(cmd, 0, "{}", "")

        with (
            patch.dict(os.environ, {"REPO_QUEUE_LANE": "code-g"}),
            patch.object(launch_one.subprocess, "run", fake_run),
        ):
            launch_one.queue("health")
        self.assertIsNotNone(seen[0])
        self.assertNotIn("REPO_QUEUE_LANE", seen[0])


class TestCli(unittest.TestCase):
    def test_one_queue_code_stream_preflight_uses_exact_broker_queue(self):
        def broker(path, body):
            self.assertEqual(path, "/list")
            if body["queue"] == "code" and body["status"] == "handed_off":
                return {"rows": [sink_row(queue="code")]}
            return {"rows": []}

        out = io.StringIO()
        with (
            patch.object(poll, "_broker_post", side_effect=broker) as request,
            live_and_room(),
            patch.object(launch_one, "hard_stop_reason", return_value=None),
            patch.object(launch_one, "queue") as mutate,
            contextlib.redirect_stdout(out),
        ):
            rc = launch_one.main(["launch_one.py", "--preflight", "code:777"])
        self.assertEqual(rc, 0)
        self.assertEqual(
            [(c.args[1]["queue"], c.args[1]["status"]) for c in request.call_args_list],
            [("code", "claimed"), ("code", "handed_off")],
        )
        (record,) = json.loads(out.getvalue())
        self.assertTrue(record["ok"], record)
        self.assertEqual(record["repo"], "developing-today/code")
        self.assertEqual(record["directory"], PRIMARY)
        self.assertIn("--queue code", record["would"][0])
        mutate.assert_not_called()

    def test_bad_spec_is_usage_error(self):
        self.assertEqual(launch_one.main(["launch_one.py", "--preflight", "bogus"]), 2)
        self.assertEqual(launch_one.main(["launch_one.py", "--launch", "nope:1"]), 2)

    def test_launch_takes_exactly_one_spec(self):
        self.assertEqual(
            launch_one.main(["launch_one.py", "--launch", f"{QUEUE}:1", f"{QUEUE}:2"]),
            2,
        )

    def test_ref_for_dedupe_and_packet(self):
        row = claimed_row(
            progress={"lane": "opencode", "stage": "handed_off"}, payload={}
        )
        self.assertEqual(launch_one.ref_for(row), ("issue", 4242))
        row2 = claimed_row()
        self.assertEqual(launch_one.ref_for(row2), ("issue", 4242))


def session_ok(session_id, directory=PRIMARY):
    return "ok", {"id": session_id, "location": {"directory": directory}}


class TestLaunchResume(unittest.TestCase):
    """#16939 gap 2: launch_one resolves the resume hint like
    claimant step 4b, and prompt_ok is a read-back verdict."""

    def run_launch(self, *, row, fq=None, server_kw=None, room=3):
        fq = fq or FakeQueue()
        server_patches, deleted = fake_server(**(server_kw or {}))
        with (
            serve(claimed=[row]),
            patch.object(claimant, "read_mode", return_value="live"),
            patch.object(claimant, "cap_step", return_value=room),
            patch.object(launch_one, "hard_stop_reason", return_value=None),
            patch.object(launch_one, "queue", fq),
            patch.object(launch_one, "post_agent_note", return_value=(True, None)),
            server_patches,
            no_journal(),
        ):
            rec = launch_one.launch(QUEUE, 777)
        return rec, deleted, fq

    def test_hint_continues_matching_idle_session(self):
        row = claimed_row(resume_session_id="ses_wanted")
        rec, deleted, fq = self.run_launch(
            row=row,
            server_kw={"get_session": lambda sid: session_ok("ses_wanted")},
        )
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["session_id"], "ses_wanted")
        self.assertEqual(rec["requested_session_id"], "ses_wanted")
        self.assertNotIn("resume_fallback", rec)
        self.assertEqual(deleted, [])
        bind = fq.calls[0]
        self.assertEqual(bind[0], "bind")
        self.assertIn("ses_wanted", bind)

    def test_hint_from_packet_when_row_top_level_lacks_it(self):
        row = claimed_row()
        row["payload"] = dict(row["payload"], resume_session_id="ses_pkt")
        rec, _d, _fq = self.run_launch(
            row=row, server_kw={"get_session": lambda sid: session_ok("ses_pkt")}
        )
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["session_id"], "ses_pkt")
        self.assertEqual(rec["requested_session_id"], "ses_pkt")

    def test_missing_session_falls_back_and_records_substitution(self):
        row = claimed_row(resume_session_id="ses_missing")
        rec, _d, _fq = self.run_launch(
            row=row, server_kw={"get_session": lambda sid: ("gone", None)}
        )
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["session_id"], "ses_new1")
        self.assertEqual(rec["requested_session_id"], "ses_missing")
        self.assertEqual(rec["resume_fallback"], "missing_session")

    def test_wrong_worktree_session_falls_back_without_reusing_it(self):
        row = claimed_row(resume_session_id="ses_elsewhere")
        rec, deleted, fq = self.run_launch(
            row=row,
            server_kw={
                "get_session": lambda sid: session_ok(
                    "ses_elsewhere", directory="/somewhere/else"
                )
            },
        )
        self.assertTrue(rec["ok"], rec)
        self.assertEqual(rec["session_id"], "ses_new1")
        self.assertEqual(rec["resume_fallback"], "worktree_mismatch")
        self.assertEqual(deleted, [])
        self.assertTrue(
            all("ses_elsewhere" not in call for call in fq.calls),
            f"the foreign session must never be bound: {fq.calls}",
        )

    def test_busy_session_launches_nothing(self):
        row = claimed_row(resume_session_id="ses_busy")
        rec, deleted, fq = self.run_launch(
            row=row,
            server_kw={
                "get_session": lambda sid: session_ok("ses_busy"),
                "active_ids": {"ses_busy"},
            },
        )
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["reason"], "busy_session")
        self.assertEqual(rec["phase"], "resume")
        self.assertEqual(fq.calls, [])
        self.assertEqual(deleted, [])

    def test_unknown_session_launches_nothing(self):
        row = claimed_row(resume_session_id="ses_unknown")
        rec, _d, fq = self.run_launch(
            row=row, server_kw={"get_session": lambda sid: ("unknown", None)}
        )
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["reason"], "session_state_unknown")
        self.assertEqual(fq.calls, [])

    def test_bind_failure_keeps_the_resumed_session(self):
        row = claimed_row(resume_session_id="ses_wanted")
        rec, deleted, _fq = self.run_launch(
            row=row,
            fq=FakeQueue(bind_rc=1),
            server_kw={"get_session": lambda sid: session_ok("ses_wanted")},
        )
        self.assertFalse(rec["ok"])
        self.assertEqual(rec["phase"], "bind")
        self.assertEqual(rec["session_cleanup"], "resumed_session_kept")
        self.assertEqual(deleted, [])

    def test_prompt_send_ok_but_readback_empty_is_unverified(self):
        rec, _d, _fq = self.run_launch(
            row=claimed_row(), server_kw={"readback": "empty"}
        )
        self.assertFalse(rec["ok"])
        self.assertTrue(rec["prompt_send_ok"])
        self.assertFalse(rec["prompt_ok"])
        self.assertEqual(rec["prompt_readback_messages"], 0)
        self.assertTrue(rec["reason"].startswith("prompt_unverified"))

    def test_prompt_send_ok_but_readback_unreadable_is_unverified(self):
        rec, _d, _fq = self.run_launch(
            row=claimed_row(), server_kw={"readback": "unreadable"}
        )
        self.assertFalse(rec["ok"])
        self.assertFalse(rec["prompt_ok"])
        self.assertIsNone(rec["prompt_readback_messages"])
        self.assertTrue(rec["reason"].startswith("prompt_unverified"))

    def test_prompt_send_failure_stays_prompt_failed(self):
        rec, _d, _fq = self.run_launch(
            row=claimed_row(), server_kw={"prompt_ok": False}
        )
        self.assertFalse(rec["ok"])
        self.assertFalse(rec["prompt_send_ok"])
        self.assertTrue(rec["reason"].startswith("prompt_failed"))


class TestRoutingDecision(unittest.TestCase):
    """Oracle: #1187 criterion 4 + routing-policy.md §§1-2 — Workhorse
    is the default route, and every frontier-tier (Specialist/Summit)
    launch carries a recorded escalation reason in its record."""

    def test_default_route_is_workhorse_tier(self):
        decision = launch_one.routing_decision(claimed_row())
        self.assertEqual(decision["route"], "opencode-route/workhorse")
        self.assertEqual(decision["tier"], "workhorse")
        self.assertIsNone(decision["escalation_reason"])
        self.assertIsNone(decision["escalation_reason_recorded"])

    def test_frontier_route_with_recorded_reason(self):
        row = sink_row()
        row["payload"]["route"] = "opencode-route/summit"
        row["payload"]["escalation_reason"] = "design-mill: owns #4242 end-to-end"
        decision = launch_one.routing_decision(row)
        self.assertEqual(decision["tier"], "frontier")
        self.assertEqual(
            decision["escalation_reason"], "design-mill: owns #4242 end-to-end"
        )
        self.assertTrue(decision["escalation_reason_recorded"])

    def test_frontier_route_without_reason_is_flagged(self):
        row = sink_row()
        row["payload"]["route"] = "opencode-route/specialist"
        decision = launch_one.routing_decision(row)
        self.assertEqual(decision["tier"], "frontier")
        self.assertIsNone(decision["escalation_reason"])
        self.assertFalse(decision["escalation_reason_recorded"])

    def test_reason_on_dict_route_and_progress_precedence(self):
        row = claimed_row(
            progress={
                "lane": "opencode",
                "stage": "handed_off",
                "route": {"providerID": "opencode-route", "id": "summit"},
                "escalation_reason": "failed workhorse attempt on run 12",
            }
        )
        decision = launch_one.routing_decision(row)
        self.assertEqual(decision["tier"], "frontier")
        self.assertEqual(
            decision["escalation_reason"], "failed workhorse attempt on run 12"
        )
        self.assertTrue(decision["escalation_reason_recorded"])

    def test_unknown_leaf_is_unclassified_not_default(self):
        row = sink_row()
        row["payload"]["route"] = "opencode-route/experimental-x"
        decision = launch_one.routing_decision(row)
        self.assertEqual(decision["tier"], "unclassified")
        self.assertIsNone(decision["escalation_reason_recorded"])


class TestPromptHarvestMetadata(unittest.TestCase):
    def test_prompt_requires_exact_pr_checkpoint_for_harvest(self):
        prompt = launch_one.build_prompt(
            claimed_row(),
            ("issue", 4242),
            "developing-today/code",
            "/tmp/task-worktree",
            "ses_1",
            "repo-worker-code",
        )
        self.assertIn("checkpoint its `pr_number`", prompt)
        self.assertIn("re-reads that exact PR", prompt)


if __name__ == "__main__":
    unittest.main()
