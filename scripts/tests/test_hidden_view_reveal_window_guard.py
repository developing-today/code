import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hidden_view_reveal_window_guard import check_reveals

GOOD = {
    "round": 1,
    "seat": "a",
    "owner": "a",
    "commit_tick": 1,
    "close_tick": 5,
    "reveal_tick": 6,
    "deadline_tick": 10,
    "nonce": "n" * 32,
    "viewers": ["a"],
}


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(check_reveals([GOOD]), [])

    def test_early(self):
        self.assertIn(
            "reveal-before-close:1:a", check_reveals([dict(GOOD, reveal_tick=4)])
        )

    def test_late(self):
        self.assertIn(
            "reveal-after-deadline:1:a", check_reveals([dict(GOOD, reveal_tick=11)])
        )

    def test_missing_commit_reveal(self):
        f = check_reveals([dict(GOOD, commit_tick=None, reveal_tick=None)])
        self.assertIn("missing-commit:1:a", f)
        self.assertIn("missing-reveal:1:a", f)

    def test_commit_after_close(self):
        self.assertIn(
            "commit-after-close:1:a", check_reveals([dict(GOOD, commit_tick=6)])
        )

    def test_nonce_reuse_and_short(self):
        self.assertTrue(
            any(
                x.startswith("nonce-reuse:2:a")
                for x in check_reveals([GOOD, dict(GOOD, round=2)])
            )
        )
        self.assertIn("nonce-too-short:1:a", check_reveals([dict(GOOD, nonce="x")]))

    def test_leak_and_public(self):
        self.assertIn(
            "pre-reveal-leak:1:a:b", check_reveals([dict(GOOD, viewers=["a", "b"])])
        )
        self.assertEqual(
            check_reveals([dict(GOOD, viewers=["a", "b"], public=True)]), []
        )

    def test_duplicate(self):
        f = check_reveals([GOOD, dict(GOOD, nonce="m" * 32)])
        self.assertIn("duplicate-reveal:1:a", f)


if __name__ == "__main__":
    unittest.main()
