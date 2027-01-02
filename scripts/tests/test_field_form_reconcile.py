import csv
import io
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import field_form_reconcile as ff


class FieldFormTest(unittest.TestCase):
    def setUp(self):
        self.r = ff.Reconciler(ff._demo_form())
        self.answers = {
            "site": "café",
            "hazard": "no",
            "hazard_detail": ff.SKIP,
            "photo": ff.SKIP,
        }

    def test_submit_twice_one_durable_response(self):
        first = self.r.submit("d1", 2, self.answers, "k1")
        again = self.r.submit("d1", 2, self.answers, "k1")
        self.assertTrue(again["duplicate"])
        self.assertEqual(first["response_id"], again["response_id"])
        self.assertEqual(len(self.r.responses), 1)

    def test_acknowledgments_and_working_draft_cannot_change_accepted_answers(self):
        answers = {
            **self.answers,
            "photo": {"opt_in": True, "note": "café", "tags": ["inside"]},
        }
        first = self.r.submit("d1", 2, answers, "k1")
        self.assertTrue(first["ok"])
        answers["site"] = "edited draft"
        answers["photo"]["tags"].append("draft edit")
        first["answers"]["photo"]["note"] = "edited first acknowledgment"

        again = self.r.submit("d1", 2, answers, "k1")
        self.assertTrue(again["duplicate"])
        self.assertEqual(again["response_id"], first["response_id"])
        self.assertEqual(
            again["answers"]["photo"],
            {"opt_in": True, "note": "café", "tags": ["inside"]},
        )
        again["answers"]["photo"]["tags"].append("edited retry acknowledgment")

        exported = json.loads(self.r.export_json())
        self.assertEqual(len(exported), 1)
        self.assertEqual(exported[0]["site"], "café")
        self.assertEqual(
            exported[0]["photo"], {"opt_in": True, "note": "café", "tags": ["inside"]}
        )
        self.assertIn("café", self.r.export_csv())
        self.assertNotIn("edited draft", self.r.export_csv())

    def test_branching_required_and_skip(self):
        bad = {**self.answers, "hazard": "yes"}
        r = self.r.submit("d1", 2, bad, "k1")
        self.assertIn("required:hazard_detail", r["errors"])
        hidden = {**self.answers, "hazard_detail": "leak"}
        r = self.r.submit("d1", 2, hidden, "k2")
        self.assertIn("hidden-answered:hazard_detail", r["errors"])

    def test_revision_no_silent_coercion(self):
        r = self.r.submit("d1", 1, self.answers, "k1")
        self.assertEqual(r["refusal"], "form-revision-no-silent-coercion")
        ok = self.r.submit("d1", 1, self.answers, "k1", migrations={1: lambda a: a})
        self.assertTrue(ok["ok"])

    def test_camera_opt_in_or_typed_note(self):
        bad = {**self.answers, "photo": {"blob": "x"}}
        self.assertIn(
            "opt-in-or-note:photo", self.r.submit("d1", 2, bad, "k1")["errors"]
        )
        good = {**self.answers, "photo": {"note": "typed instead"}}
        self.assertTrue(self.r.submit("d1", 2, good, "k2")["ok"])

    def test_note_does_not_authorize_camera_or_location_payload(self):
        form = ff.Form(
            "inspection",
            2,
            [{"name": kind, "kind": kind} for kind in ("camera", "location")],
        )
        for kind, payload in (
            ("camera", {"blob": "fixture"}),
            ("location", {"point": [1, 2]}),
        ):
            with self.subTest(kind=kind):
                r = ff.Reconciler(form)
                for bad in (
                    {**payload, "note": "typed instead"},
                    {**payload, "opt_in": False, "note": "typed instead"},
                    {**payload, "opt_in": "false"},
                    {"note": "   "},
                    {"note": 123},
                ):
                    result = r.submit("d", 2, {kind: bad}, "k")
                    self.assertEqual(result["errors"], [f"opt-in-or-note:{kind}"])
                    self.assertEqual(r.responses, {})
                note = {"opt_in": False, "note": "café"}
                self.assertTrue(r.submit("d", 2, {kind: note}, "k")["ok"])
                allowed = {**payload, "opt_in": True}
                self.assertTrue(r.submit("d2", 2, {kind: allowed}, "k2")["ok"])
                self.assertEqual(
                    json.loads(r.export_json()), [{kind: note}, {kind: allowed}]
                )

    def test_unknown_answers_and_migrations_are_refused_without_receipts(self):
        extra = {**self.answers, "undeclared": "fixture"}
        bad = self.r.submit("d1", 2, extra, "k1")
        self.assertEqual(bad["errors"], ["unknown-field:undeclared"])
        self.assertFalse(self.r.responses)
        bad = self.r.submit(
            "d1", 1, self.answers, "k1", migrations={1: lambda a: extra}
        )
        self.assertEqual(bad["errors"], ["unknown-field:undeclared"])
        self.assertFalse(self.r.responses)
        bad = self.r.submit("d1", 1, self.answers, "k1", migrations={1: lambda a: []})
        self.assertEqual(bad["errors"], ["invalid-answer-map"])
        self.assertFalse(self.r.responses)
        bad = self.r.submit("d1", 2, {**self.answers, "site": float("nan")}, "k1")
        self.assertEqual(bad["errors"], ["invalid-json-answer"])
        self.assertFalse(self.r.responses)
        bad = self.r.submit("d1", 2, {**self.answers, "site": {1: "coerced"}}, "k1")
        self.assertEqual(bad["errors"], ["invalid-json-answer"])
        self.assertFalse(self.r.responses)
        bad = self.r.submit("d1", 1, [], "k1", migrations={1: lambda a: a})
        self.assertEqual(bad["errors"], ["invalid-answer-map"])
        self.assertFalse(self.r.responses)
        self.assertTrue(self.r.submit("d1", 2, self.answers, "k1")["ok"])
        self.assertEqual(len(self.r.responses), 1)

    def test_csv_keeps_attachment_notes_without_exporting_payloads(self):
        form = ff.Form(
            "inspection",
            2,
            [
                {"name": "photo", "kind": "camera"},
                {"name": "position", "kind": "location"},
            ],
        )
        r = ff.Reconciler(form)
        answers = {
            "photo": {"note": "café, 雨"},
            "position": {
                "opt_in": True,
                "note": 'line "one"\nline two',
                "point": [1, 2],
            },
        }
        self.assertTrue(r.submit("d", 2, answers, "k")["ok"])
        exported = r.export_csv()
        self.assertEqual(
            list(csv.DictReader(io.StringIO(exported))),
            [
                {"photo": "café, 雨", "position": 'line "one"\nline two'},
            ],
        )
        self.assertNotIn("[1, 2]", exported)
        self.assertEqual(json.loads(r.export_json()), [answers])

    def test_bounded_storage(self):
        small = ff.Reconciler(ff._demo_form(), max_bytes=10)
        r = small.submit("d1", 2, self.answers, "k1")
        self.assertEqual(r["refusal"], "draft-storage-bound")

    def test_unicode_exports_lossless(self):
        self.r.submit("d1", 2, self.answers, "k1")
        self.assertIn("café", self.r.export_json())
        self.assertIn("café", self.r.export_csv())

    def test_attachment_omissions_listed(self):
        self.assertEqual(self.r.attachment_omissions(self.answers), ["photo"])


if __name__ == "__main__":
    unittest.main()
