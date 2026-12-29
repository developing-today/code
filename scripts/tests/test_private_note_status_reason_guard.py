import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from private_note_status_reason_guard import evaluate

OK = {
    "private_note_in_public": False,
    "correction_mutates_original": False,
    "search_scope": "owner",
    "status_reason_contains_private": False,
    "superseded": True,
    "supersede_chain_intact": True,
    "hard_deleted": True,
    "tombstone_kept": True,
    "visible_to_non_owner": False,
    "export_includes_private": True,
    "export_marks_private": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_0(self):
        self.assertIn(
            "private-note-in-public",
            evaluate(dict(OK, **{"private_note_in_public": True})),
        )

    def test_1(self):
        self.assertIn(
            "correction-mutates-original",
            evaluate(dict(OK, **{"correction_mutates_original": True})),
        )

    def test_2(self):
        self.assertIn(
            "search-escapes-owner-scope", evaluate(dict(OK, **{"search_scope": "all"}))
        )

    def test_3(self):
        self.assertIn(
            "status-reason-carries-private",
            evaluate(dict(OK, **{"status_reason_contains_private": True})),
        )

    def test_4(self):
        self.assertIn(
            "supersede-chain-broken",
            evaluate(dict(OK, **{"supersede_chain_intact": False})),
        )

    def test_5(self):
        self.assertIn(
            "hard-delete-without-tombstone",
            evaluate(dict(OK, **{"tombstone_kept": False})),
        )

    def test_6(self):
        self.assertIn(
            "visible-to-non-owner", evaluate(dict(OK, **{"visible_to_non_owner": True}))
        )

    def test_7(self):
        self.assertIn(
            "export-private-unmarked",
            evaluate(dict(OK, **{"export_marks_private": False})),
        )


if __name__ == "__main__":
    unittest.main()
