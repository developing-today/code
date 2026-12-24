import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_enforcement_guard import DENIAL, Request, evaluate, summary_classification


class T(unittest.TestCase):
    def test_all_surfaces_allow_authorized(self):
        for surface in ("history", "media", "summary"):
            self.assertTrue(evaluate(Request(surface, "drew", True, True))["allowed"])
        self.assertTrue(
            evaluate(Request("export", "drew", True, True, purpose="backup"))["allowed"]
        )
        self.assertTrue(
            evaluate(Request("job", "drew", True, True, job_principal="drew"))[
                "allowed"
            ]
        )

    def test_absent_and_forbidden_identical(self):
        absent = evaluate(Request("history", "drew", False, True))
        forbidden = evaluate(Request("history", "drew", True, False))
        self.assertEqual(absent, forbidden)
        self.assertEqual(absent, DENIAL)

    def test_no_principal_denied(self):
        self.assertEqual(evaluate(Request("history", None, True, True)), DENIAL)

    def test_unknown_surface_denied(self):
        self.assertEqual(evaluate(Request("admin", "drew", True, True)), DENIAL)

    def test_export_requires_purpose(self):
        self.assertEqual(evaluate(Request("export", "drew", True, True)), DENIAL)

    def test_media_reevaluated_at_fetch(self):
        self.assertEqual(
            evaluate(Request("media", "drew", True, True, evaluated_at="link_mint")),
            DENIAL,
        )

    def test_job_runs_as_initiating_principal(self):
        self.assertEqual(
            evaluate(Request("job", "drew", True, True, job_principal="service")),
            DENIAL,
        )

    def test_summary_inherits_highest_classification(self):
        self.assertEqual(
            summary_classification(["public", "sensitive", "private"]), "sensitive"
        )
        self.assertEqual(summary_classification([]), "sensitive")


if __name__ == "__main__":
    unittest.main()
