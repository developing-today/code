import sys, unittest

sys.path.insert(0, "scripts")
from starter_matrix_gap_guard import MatrixGame, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate([MatrixGame("tetris", "das-arr", True, True, True, True)]), []
        )

    def test_bad_game(self):
        self.assertTrue(
            any(
                "not in" in x
                for x in validate(
                    [MatrixGame("chess", "turn-based", True, True, True, True)]
                )
            )
        )

    def test_wrong_timing(self):
        self.assertTrue(
            any(
                "timing" in x
                for x in validate(
                    [MatrixGame("tetris", "turn-based", True, True, True, True)]
                )
            )
        )

    def test_no_catalogue(self):
        self.assertTrue(
            any(
                "catalogue" in x
                for x in validate(
                    [MatrixGame("go", "turn-based", False, True, True, True)]
                )
            )
        )

    def test_no_web(self):
        self.assertTrue(
            any(
                "web" in x
                for x in validate(
                    [MatrixGame("go", "turn-based", True, False, True, True)]
                )
            )
        )

    def test_no_stdio(self):
        self.assertTrue(
            any(
                "stdio" in x
                for x in validate(
                    [MatrixGame("go", "turn-based", True, True, False, True)]
                )
            )
        )

    def test_no_conformance(self):
        self.assertTrue(
            any(
                "conformance" in x
                for x in validate(
                    [MatrixGame("go", "turn-based", True, True, True, False)]
                )
            )
        )

    def test_lockstep_unproven(self):
        self.assertTrue(
            any(
                "lockstep" in x
                for x in validate(
                    [MatrixGame("pong", "lockstep", True, True, True, True, False)]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
