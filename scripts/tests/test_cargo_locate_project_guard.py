import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_locate_project_guard import audit_source


class LocateProjectGuardTest(unittest.TestCase):
    def test_canonical_form_ok(self):
        src = (
            'root=$(dirname "$(cargo locate-project --workspace '
            '--message-format plain)")\n'
        )
        self.assertEqual(audit_source(src), [])

    def test_parent_loop_flagged(self):
        src = "while [ ! -f Cargo.toml ]; do cd ..; done\n"
        self.assertGreaterEqual(len(audit_source(src)), 1)

    def test_cd_dotdot_flagged(self):
        self.assertEqual(len(audit_source("cd ..\nmake\n")), 1)

    def test_hardcoded_relative_root_flagged(self):
        src = "cargo build --manifest-path ../../Cargo.toml\n"
        self.assertEqual(len(audit_source(src)), 1)

    def test_missing_workspace_flagged(self):
        src = "cargo locate-project --message-format plain\n"
        findings = audit_source(src)
        self.assertEqual(len(findings), 1)
        self.assertIn("--workspace", findings[0])

    def test_missing_plain_format_flagged(self):
        src = "cargo locate-project --workspace\n"
        self.assertEqual(len(audit_source(src)), 1)

    def test_json_format_flagged(self):
        src = "cargo locate-project --workspace --message-format json\n"
        self.assertEqual(len(audit_source(src)), 1)

    def test_empty_source_flagged(self):
        self.assertEqual(len(audit_source("")), 1)


if __name__ == "__main__":
    unittest.main()
