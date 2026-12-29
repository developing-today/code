import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from server_switch_wiring_guard import REQUIRED_STEPS, check_wiring

GOOD = {
    "steps": list(REQUIRED_STEPS),
    "hooks": {s: True for s in REQUIRED_STEPS},
    "rollback": "stay on origin",
    "target_validated": True,
}


class T(unittest.TestCase):
    def test_good_ready(self):
        self.assertEqual(check_wiring(GOOD), [])

    def test_missing_hook(self):
        w = dict(GOOD, hooks={**GOOD["hooks"], "preserve-drafts": False})
        self.assertEqual(check_wiring(w), ["missing-hook:preserve-drafts"])

    def test_missing_step(self):
        w = dict(GOOD, steps=[s for s in REQUIRED_STEPS if s != "refresh-identity"])
        self.assertIn("missing-step:refresh-identity", check_wiring(w))

    def test_out_of_order(self):
        w = dict(
            GOOD,
            steps=[
                "refresh-identity",
                "preserve-drafts",
                "reconnect-world-socket",
                "reload-changed-assets",
            ],
        )
        self.assertIn("steps-out-of-order", check_wiring(w))

    def test_unknown_step(self):
        w = dict(GOOD, steps=list(REQUIRED_STEPS) + ["wipe-drafts"])
        self.assertIn("unknown-step:wipe-drafts", check_wiring(w))

    def test_duplicate_step(self):
        w = dict(GOOD, steps=list(REQUIRED_STEPS) + ["preserve-drafts"])
        self.assertIn("duplicate-step", check_wiring(w))

    def test_no_rollback(self):
        self.assertIn("no-rollback-declared", check_wiring(dict(GOOD, rollback="  ")))

    def test_target_not_validated(self):
        self.assertIn(
            "target-not-validated", check_wiring(dict(GOOD, target_validated=False))
        )


if __name__ == "__main__":
    unittest.main()
