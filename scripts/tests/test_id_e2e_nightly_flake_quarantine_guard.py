import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_e2e_nightly_flake_quarantine_guard import validate_quarantine


def entry(**kw):
    d = {
        "test": "e2e::login",
        "owner": "felix",
        "expires": "2027-01-15",
        "counted_as_pass": False,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_quarantine([entry()], 200, "2026-12-24"), [])

    def test_missing_owner(self):
        self.assertTrue(
            any(
                "without owner" in x
                for x in validate_quarantine([entry(owner="")], 200, "2026-12-24")
            )
        )

    def test_missing_expiry(self):
        self.assertTrue(
            any(
                "without expiry" in x
                for x in validate_quarantine([entry(expires="")], 200, "2026-12-24")
            )
        )

    def test_expired(self):
        self.assertTrue(
            any(
                "expired" in x
                for x in validate_quarantine(
                    [entry(expires="2026-12-01")], 200, "2026-12-24"
                )
            )
        )

    def test_counted_as_pass(self):
        self.assertTrue(
            any(
                "counted as pass" in x
                for x in validate_quarantine(
                    [entry(counted_as_pass=True)], 200, "2026-12-24"
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(
            any(
                "duplicate" in x
                for x in validate_quarantine([entry(), entry()], 200, "2026-12-24")
            )
        )

    def test_share_cap(self):
        es = [entry(test=f"e2e::{i}") for i in range(20)]
        self.assertTrue(
            any("share cap" in x for x in validate_quarantine(es, 200, "2026-12-24"))
        )

    def test_reenable_needs_evidence(self):
        self.assertTrue(
            any(
                "green evidence" in x
                for x in validate_quarantine(
                    [entry(re_enabled=True)], 200, "2026-12-24"
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
