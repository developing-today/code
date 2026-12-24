import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_add_dryrun_guard import audit_command


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(
            audit_command("cargo add serde --dry-run -F derive --no-default-features"),
            [],
        )

    def test_missing_dry_run_automated(self):
        self.assertTrue(audit_command("cargo add serde"))

    def test_manual_may_skip_dry_run(self):
        self.assertEqual(audit_command("cargo add serde", automated=False), [])

    def test_dev_and_build(self):
        self.assertTrue(
            any(
                "incoherent" in f
                for f in audit_command("cargo add x --dry-run --dev --build")
            )
        )

    def test_bad_feature(self):
        self.assertTrue(
            any(
                "feature" in f
                for f in audit_command("cargo add x --dry-run -F 'a/b/c'")
            )
        )

    def test_crate_feature_ok(self):
        self.assertEqual(audit_command("cargo add x --dry-run -F tokio/rt"), [])

    def test_bad_rename_and_target(self):
        f = audit_command("cargo add x --dry-run --rename 9bad --target linux")
        self.assertEqual(len(f), 2)

    def test_unknown_flag_and_no_crate(self):
        self.assertTrue(
            any("unknown" in f for f in audit_command("cargo add x --dry-run --yolo"))
        )
        self.assertTrue(
            any("no crate" in f for f in audit_command("cargo add --dry-run"))
        )


if __name__ == "__main__":
    unittest.main()
