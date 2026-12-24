import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rebuild_commit_provenance_guard import evaluate

OK = {"files_changed": True, "source_rev_recorded": True,
      "generated_changed": True, "source_changed": True,
      "author_kind": "bot", "expected_author_kind": "bot",
      "rebuild_marker": True}

class T(unittest.TestCase):
    def test_ok(self): self.assertEqual(evaluate(OK), [])
    def test_source_rev_unrecorded(self):
        self.assertIn("source-rev-unrecorded",
                      evaluate(dict(OK, source_rev_recorded=False)))
    def test_dirty_source(self):
        self.assertIn("dirty-source-baked-in",
                      evaluate(dict(OK, source_dirty=True)))
    def test_generated_without_source(self):
        self.assertIn("generated-without-source-change",
                      evaluate(dict(OK, source_changed=False)))
    def test_author_mismatch(self):
        self.assertIn("author-identity-mismatch",
                      evaluate(dict(OK, author_kind="human")))
    def test_rejected_push_landed(self):
        self.assertIn("rejected-push-reported-landed",
                      evaluate(dict(OK, push_rejected=True,
                                    reported_landed=True)))
    def test_marker_missing(self):
        self.assertIn("rebuild-marker-missing",
                      evaluate(dict(OK, rebuild_marker=False)))
    def test_no_files_changed_ok(self):
        self.assertEqual(evaluate({"files_changed": False}), [])

if __name__ == "__main__":
    unittest.main()
