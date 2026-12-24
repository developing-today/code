import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_metadata_format_guard import audit_invocations, check_metadata

DOC = {"version": 1, "packages": [{"id": "a 0.1.0"}],
       "workspace_members": ["a 0.1.0"], "target_directory": "/t",
       "workspace_root": "/w"}

class T(unittest.TestCase):
    def test_pinned_space(self):
        self.assertEqual(
            audit_invocations("cargo metadata --format-version 1"), [])
    def test_pinned_equals(self):
        self.assertEqual(
            audit_invocations("cargo metadata --format-version=1 --no-deps"),
            [])
    def test_unpinned(self):
        self.assertEqual(len(audit_invocations("cargo metadata")), 1)
    def test_wrong_version_pin(self):
        self.assertEqual(
            len(audit_invocations("cargo metadata --format-version 2")), 1)
    def test_good_doc(self): self.assertEqual(check_metadata(DOC), [])
    def test_additive_field_ignored(self):
        self.assertEqual(check_metadata(dict(DOC, future={"x": 1})), [])
    def test_missing_field(self):
        d = dict(DOC); del d["workspace_root"]
        self.assertIn("metadata-missing-field:workspace_root",
                      check_metadata(d))
    def test_version_and_member(self):
        d = dict(DOC, version=2, workspace_members=["ghost 0.1.0"])
        f = check_metadata(d)
        self.assertIn("metadata-version-not-1:2", f)
        self.assertTrue(any("not-in-packages" in x for x in f))

if __name__ == "__main__": unittest.main()
