"""Lane BT helper tests (#5065 #4921 #5715 #22117)."""

import importlib.util
import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


emit = load("babysitter_escalation_emit")
reads = load("steward_two_reads")
fresh = load("freshness_notice")
catalogue = load("catalogue_check")

POOL = {"provider": "p", "model": "m", "used_percent": 10, "state": "open"}


def record(step=2):
    return emit.build_record(
        session_id="s1",
        location="laptop",
        verdict="stalled",
        first_seen_at="2026-12-24T10:00:00Z",
        last_activity_at="2026-12-24T10:47:30Z",
        pool=POOL,
        nudges_used_today=1,
        ladder_step_reached=step,
        action_taken="nudged",
        recommended_next="park",
        evidence=["https://example.invalid/e"],
        issue=5065,
    )


class EmitTest(unittest.TestCase):
    def test_stall_derived_and_fields_present(self):
        rec = record()
        self.assertEqual(rec["stall_minutes"], 47)
        self.assertEqual(rec["schema"], "babysitter-escalation:v1")
        self.assertEqual(rec["bound"], {"task_id": None, "issue": 5065, "pr": None})

    def test_below_step_two_refused(self):
        with self.assertRaises(ValueError):
            record(step=1)

    def test_bad_verdict_and_pool_refused(self):
        with self.assertRaises(ValueError):
            emit.build_record(
                session_id="s",
                location="x",
                verdict="sleepy",
                first_seen_at="2026-12-24T10:00:00Z",
                last_activity_at="2026-12-24T10:01:00Z",
                pool=POOL,
                nudges_used_today=0,
                ladder_step_reached=2,
                action_taken="a",
                recommended_next="b",
                evidence=[],
            )

    def test_channels(self):
        self.assertIn("```json", emit.render_report(record()))
        self.assertIn("agent-note:v1", emit.render_agent_note(record()))
        with self.assertRaises(ValueError):
            emit.render_park_reason(record(step=3))
        parked = json.loads(emit.render_park_reason(record(step=4)))
        self.assertEqual(parked["ladder_step_reached"], 4)


class TwoReadsTest(unittest.TestCase):
    def test_agreeing_reads_record(self):
        snap = {"q1": {"queued": 3, "claimed": 1}}
        line = reads.ledger_line(snap, dict(snap))
        self.assertIn("q1/claimed=1", line)
        self.assertIn("q1/queued=3", line)

    def test_disagreement_refuses_and_names_cells(self):
        with self.assertRaises(ValueError) as ctx:
            reads.ledger_line({"q": {"queued": 269}}, {"q": {"queued": 243}})
        self.assertIn("269 != 243", str(ctx.exception))

    def test_missing_cell_and_bad_count(self):
        self.assertTrue(reads.compare_reads({"q": {"a": 1}}, {"q": {"a": 1, "b": 2}}))
        with self.assertRaises(ValueError):
            reads.compare_reads({"q": {"a": -1}}, {"q": {"a": -1}})


class FreshnessTest(unittest.TestCase):
    def notice(self, generation="g1", durable=True):
        return fresh.build_notice(
            source="orchestration-pass",
            scope="code",
            reason="committed",
            generation=generation,
            committed_at="2026-12-24T10:00:00Z",
            durable_commit=durable,
        )

    def test_no_notice_before_durable_commit(self):
        with self.assertRaises(ValueError):
            self.notice(durable=False)

    def test_retry_idempotent_new_generation_republishes(self):
        ledger = fresh.NoticeLedger()
        self.assertTrue(ledger.publish(self.notice()))
        self.assertFalse(ledger.publish(self.notice()))
        self.assertTrue(ledger.publish(self.notice(generation="g2")))

    def test_credential_material_refused(self):
        with self.assertRaises(ValueError):
            fresh.build_notice(
                source="x",
                scope="code",
                reason="token=abc",
                generation="g",
                committed_at="2026-12-24T10:00:00Z",
                durable_commit=True,
            )


class CatalogueTest(unittest.TestCase):
    def test_clean_rows_pass(self):
        rows = [
            {
                "surface": "cli",
                "name": "id claim set",
                "evidence": "doc",
                "source_url": "https://example.invalid",
            }
        ]
        self.assertEqual(catalogue.check_rows(rows), [])

    def test_duplicate_unclassified_missing_evidence(self):
        rows = [
            {"surface": "cli", "name": "a", "evidence": "e"},
            {"surface": "cli", "name": "a", "evidence": "e"},
            {"surface": "mystery", "name": "b"},
        ]
        errors = catalogue.check_rows(rows)
        self.assertEqual(len(errors), 3)

    def test_unverified_distinct_from_support_verdicts(self):
        rows = [{"surface": "web", "name": "x", "evidence": "e", "support": "probably"}]
        self.assertEqual(len(catalogue.check_rows(rows)), 1)
        rows[0]["support"] = "unverified"
        self.assertEqual(catalogue.check_rows(rows), [])


if __name__ == "__main__":
    unittest.main()
