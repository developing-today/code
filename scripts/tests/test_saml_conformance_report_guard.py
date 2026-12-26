import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from saml_conformance_report_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "metadata-not-uploaded", evaluate(dict(OK, **{"metadata_uploaded": False}))
        )

    def test_2(self):
        self.assertIn(
            "sp-sso-not-validated",
            evaluate(dict(OK, **{"sp_initiated_sso_validated": False})),
        )

    def test_3(self):
        self.assertIn(
            "validation-report-missing",
            evaluate(dict(OK, **{"full_report_posted": False})),
        )

    def test_4(self):
        self.assertIn(
            "findings-undispositioned",
            evaluate(dict(OK, **{"findings_fixed_or_dispositioned": False})),
        )

    def test_5(self):
        self.assertIn(
            "local-suite-red", evaluate(dict(OK, **{"local_suite_green": False}))
        )

    def test_6(self):
        self.assertIn(
            "negative-suite-not-extended",
            evaluate(dict(OK, **{"negative_suite_extended": False})),
        )

    def test_7(self):
        self.assertIn(
            "pass-claimed-without-report",
            evaluate(dict(OK, **{"pass_claimed_without_report": True})),
        )


if __name__ == "__main__":
    unittest.main()
