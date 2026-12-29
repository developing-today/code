import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from graph_creation_pipeline import *


def make():
    reg = SchemaRegistry()
    reg.register("note", 1, {"title": str, "count": int})
    return reg, AppendAdmission(
        reg, {"cli": b"k", "agent": b"a"}, {"cli": {"entity"}, "agent": {"link"}}
    )


def rec(rid="r1", kind="entity", payload=None):
    return {
        "id": rid,
        "kind": kind,
        "schema": "note",
        "schema_version": 1,
        "payload": payload or {"title": "t", "count": 1},
    }


class T(unittest.TestCase):
    def test_admit_and_project(self):
        _, p = make()
        r = rec()
        out = p.submit("cli", 0, r, sign_record(b"k", r))
        self.assertTrue(out["admitted"])
        self.assertIn("r1", p.projections)

    def test_idempotent_replay_single_notification(self):
        _, p = make()
        r = rec()
        s = sign_record(b"k", r)
        p.submit("cli", 0, r, s)
        again = p.submit("cli", 0, r, s)
        self.assertTrue(again["replayed"])
        self.assertEqual(len(p.notifications), 1)

    def test_id_conflict_refused(self):
        _, p = make()
        r = rec()
        p.submit("cli", 0, r, sign_record(b"k", r))
        r2 = rec(payload={"title": "other", "count": 9})
        with self.assertRaises(PipelineError):
            p.submit("cli", 0, r2, sign_record(b"k", r2))

    def test_scope_refused(self):
        _, p = make()
        r = rec(kind="link")
        with self.assertRaises(PipelineError):
            p.submit("cli", 0, r, sign_record(b"k", r))

    def test_bad_signature_refused(self):
        _, p = make()
        r = rec()
        with self.assertRaises(PipelineError):
            p.submit("cli", 0, r, "0" * 64)

    def test_epoch_fence(self):
        _, p = make()
        p.advance_epoch(5)
        r = rec()
        with self.assertRaises(PipelineError):
            p.submit("cli", 4, r, sign_record(b"k", r))
        self.assertTrue(p.submit("cli", 5, r, sign_record(b"k", r))["admitted"])
        with self.assertRaises(PipelineError):
            p.advance_epoch(5)

    def test_schema_immutable_and_retired(self):
        reg, p = make()
        with self.assertRaises(PipelineError):
            reg.register("note", 1, {"x": str})
        reg.register("note", 2, {"title": str, "count": int})
        reg.retire("note", 1)
        r = rec()
        with self.assertRaises(PipelineError):
            p.submit("cli", 0, r, sign_record(b"k", r))
        r2 = {**rec("r2"), "schema_version": 2}
        self.assertTrue(p.submit("cli", 0, r2, sign_record(b"k", r2))["admitted"])


if __name__ == "__main__":
    unittest.main()
