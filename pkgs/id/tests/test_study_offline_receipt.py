"""A Study Card receipt can be replayed without reopening its source answer."""

from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "apps" / "atlas-notes"))
from study_transfer import Study
from verify_study import Notebook
import citation


class OfflineStudyReceipt(unittest.TestCase):
    def test_cold_retry_replays_only_receipt_with_source_unavailable(self):
        notebook = Notebook()
        selector = {"type": citation.SELECTOR, "exact": "secret"}
        record = citation.create(notebook.doc, selector)
        unavailable = {"kind": "unavailable"}
        with TemporaryDirectory() as scratch:
            path = Path(scratch) / "study"
            study = Study(path, lambda: 0)

            def call(operation, reader="local-reader", **fields):
                return study.handle({"op": operation, "session": reader, **fields}, notebook)

            key = call("preview", citation=record, question="What is the word?")["id"]
            self.assertEqual(call("confirm", id=key), {"kind": "saved", "id": key})
            attempt = call("reveal", id=key)["attempt"]
            accepted = call("grade", id=key, attempt=attempt, mark="remember")
            self.assertEqual(accepted, {
                "kind": "graded", "card_id": key, "box": 1, "interval": 1, "due_day": 1,
            })
            progress = call("progress")
            persisted = study.path.read_bytes()

            notebook.allow = False
            study = Study(path, lambda: 0)
            self.assertEqual(call("grade", id=key, attempt=attempt, mark="remember"), accepted)
            self.assertEqual(call("grade", id=key, attempt=attempt, mark="miss"), unavailable)
            self.assertEqual(call("grade", "other-reader", id=key, attempt=attempt, mark="remember"), unavailable)
            self.assertEqual(call("reveal", id=key), unavailable)
            self.assertEqual(call("copy", id=key), unavailable)

            # An identical quotation under another revision is not the original.
            notebook.allow = True
            notebook.doc["source"] = {"source_id": "note-a", "revision_id": "replacement"}
            self.assertEqual(call("reveal", id=key), unavailable)
            self.assertEqual(call("grade", id=key, attempt=attempt, mark="remember"), accepted)
            self.assertEqual(call("progress"), progress)
            self.assertEqual(study.path.read_bytes(), persisted)
            self.assertNotIn(b"secret", persisted)
            self.assertNotIn(attempt.encode(), persisted)


    def test_cold_retry_does_not_report_new_grade_for_an_old_attempt(self):
        notebook = Notebook()
        record = citation.create(notebook.doc, {"type": citation.SELECTOR, "exact": "secret"})
        unavailable = {"kind": "unavailable"}
        with TemporaryDirectory() as scratch:
            path = Path(scratch) / "study"
            study = Study(path, lambda: 0)

            def call(operation, **fields):
                return study.handle({"op": operation, "session": "local-reader", **fields}, notebook)

            key = call("preview", citation=record, question="What is the word?")["id"]
            self.assertEqual(call("confirm", id=key), {"kind": "saved", "id": key})
            first = call("reveal", id=key)["attempt"]
            self.assertEqual(call("grade", id=key, attempt=first, mark="remember"), {
                "kind": "graded", "card_id": key, "box": 1, "interval": 1, "due_day": 1,
            })
            self.assertEqual(call("day", day=1)["day"], 1)
            latest = call("reveal", id=key)["attempt"]
            self.assertNotEqual(first, latest)
            second_grade = call("grade", id=key, attempt=latest, mark="miss")
            self.assertEqual(second_grade, {
                "kind": "graded", "card_id": key, "box": 0, "interval": 1, "due_day": 2,
            })
            progress = call("progress")
            persisted = study.path.read_bytes()

            notebook.allow = False
            study = Study(path, lambda: 0)
            self.assertEqual(call("grade", id=key, attempt=first, mark="remember"), unavailable)
            self.assertEqual(call("grade", id=key, attempt=first, mark="miss"), unavailable)
            self.assertEqual(call("grade", id=key, attempt=latest, mark="miss"), second_grade)
            self.assertEqual(call("progress"), progress)
            self.assertEqual(study.path.read_bytes(), persisted)


if __name__ == "__main__":
    unittest.main()
