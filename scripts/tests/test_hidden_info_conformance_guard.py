import sys, unittest

sys.path.insert(0, "scripts")
from hidden_info_conformance_guard import HiddenGame, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate([HiddenGame("battleship", True, True, True, True, True, 2, 2)]), []
        )

    def test_bad_game(self):
        self.assertTrue(
            any(
                "not in" in x
                for x in validate(
                    [HiddenGame("chess", True, True, True, True, True, 2, 2)]
                )
            )
        )

    def test_no_projection(self):
        self.assertTrue(
            any(
                "projection" in x
                for x in validate(
                    [HiddenGame("poker", False, True, True, True, True, 2, 9)]
                )
            )
        )

    def test_no_leak(self):
        self.assertTrue(
            any(
                "leak" in x
                for x in validate(
                    [HiddenGame("poker", True, False, True, True, True, 2, 9)]
                )
            )
        )

    def test_no_commit(self):
        self.assertTrue(
            any(
                "commit-reveal" in x
                for x in validate(
                    [HiddenGame("poker", True, True, False, True, True, 2, 9)]
                )
            )
        )

    def test_no_journal(self):
        self.assertTrue(
            any(
                "journal" in x
                for x in validate(
                    [HiddenGame("poker", True, True, True, False, True, 2, 9)]
                )
            )
        )

    def test_shuffle_ungated(self):
        self.assertTrue(
            any(
                "shuffle" in x
                for x in validate(
                    [HiddenGame("poker", True, True, True, True, False, 2, 9)]
                )
            )
        )

    def test_bad_seats(self):
        self.assertTrue(
            any(
                "seat" in x
                for x in validate(
                    [HiddenGame("poker", True, True, True, True, True, 0, 0)]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
