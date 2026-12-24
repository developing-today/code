import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from main_broken_epic_guard import audit, audit_new_issue, LABEL


def child(**kw):
    d = {
        "number": 1,
        "labels": [LABEL],
        "sub_issue": True,
        "state": "open",
        "owner": "felix",
        "age_days": 1,
        "triaged": True,
        "workflow": "id",
        "run_id": 9,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit([child()]), [])

    def test_missing_label(self):
        self.assertTrue(any("label" in f for f in audit([child(labels=[])])))

    def test_unlinked(self):
        self.assertTrue(any("sub-issue" in f for f in audit([child(sub_issue=False)])))

    def test_duplicate(self):
        self.assertTrue(
            any("duplicate" in f for f in audit([child(), child(number=2)]))
        )

    def test_unowned(self):
        self.assertTrue(any("without owner" in f for f in audit([child(owner=None)])))

    def test_stale_untriaged(self):
        self.assertTrue(
            any(
                "without triage" in f
                for f in audit([child(age_days=30, triaged=False)])
            )
        )

    def test_closed_no_evidence(self):
        self.assertTrue(
            any("fix evidence" in f for f in audit([child(state="closed")]))
        )

    def test_new_issue(self):
        self.assertEqual(
            audit_new_issue(
                {"labels": [LABEL], "sub_issue": True, "workflow": "id", "run_id": 1}
            ),
            [],
        )
        self.assertEqual(len(audit_new_issue({})), 3)


if __name__ == "__main__":
    unittest.main()
