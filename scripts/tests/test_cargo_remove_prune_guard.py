import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_remove_prune_guard import audit_plan

GOOD = [
    "cargo remove -p app unused --dev --dry-run",
    "cargo remove -p app unused --dev",
    "cargo metadata --locked --format-version 1",
]


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_plan(GOOD), [])

    def test_no_preview(self):
        f = audit_plan(["cargo remove -p app unused", "cargo check --locked"])
        self.assertTrue(any("preview" in x for x in f))

    def test_different_preview(self):
        f = audit_plan(
            [
                "cargo remove -p app other --dry-run",
                "cargo remove -p app unused",
                "cargo check --locked",
            ]
        )
        self.assertTrue(any("preview" in x for x in f))

    def test_no_locked_verification(self):
        self.assertTrue(any("--locked" in x for x in audit_plan(GOOD[:2])))

    def test_workspace_scope_required(self):
        f = audit_plan(
            [
                "cargo remove unused --dry-run",
                "cargo remove unused",
                "cargo check --locked",
            ]
        )
        self.assertTrue(any("-p" in x for x in f))

    def test_non_workspace_ok(self):
        cmds = [
            "cargo remove unused --dry-run",
            "cargo remove unused",
            "cargo check --locked",
        ]
        self.assertEqual(audit_plan(cmds, workspace=False), [])

    def test_preview_only(self):
        self.assertTrue(any("never applied" in x for x in audit_plan(GOOD[:1])))

    def test_no_crate_and_scope_conflict(self):
        f = audit_plan(["cargo remove -p app --dev --build --dry-run"])
        self.assertTrue(any("no dependency" in x for x in f))
        self.assertTrue(any("incoherent" in x for x in f))


if __name__ == "__main__":
    unittest.main()
