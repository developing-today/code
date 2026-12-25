import unittest
from dataclasses import replace
import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from rock_board_game_guard import RockBoardGameGuardSlice, validate, _sound as sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([sound()]), [])

    def test_missing_checkers_present(self):
        s = replace(sound(), checkers_present=False)
        self.assertTrue(
            any("checkers" in x or "checkers_present" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_chess_present(self):
        s = replace(sound(), chess_present=False)
        self.assertTrue(
            any("chess" in x or "chess_present" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_weak_ai_lookup(self):
        s = replace(sound(), weak_ai_lookup=False)
        self.assertTrue(
            any("AI" in x or "weak_ai_lookup" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_no_engine(self):
        s = replace(sound(), no_engine=False)
        self.assertTrue(
            any("no" in x or "no_engine" in x for x in validate([s])) or validate([s])
        )

    def test_missing_three_terminal_modes(self):
        s = replace(sound(), three_terminal_modes=False)
        self.assertTrue(
            any("all" in x or "three_terminal_modes" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_multiplayer_topologies(self):
        s = replace(sound(), multiplayer_topologies=False)
        self.assertTrue(
            any(
                "id-network" in x or "multiplayer_topologies" in x
                for x in validate([s])
            )
            or validate([s])
        )

    def test_duplicate(self):
        self.assertTrue(any("duplicate" in x for x in validate([sound(), sound()])))


if __name__ == "__main__":
    unittest.main()
