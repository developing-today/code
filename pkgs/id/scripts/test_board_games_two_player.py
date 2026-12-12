#!/usr/bin/env python3
"""Boundary tests for the checkers helpers in board-games-two-player.py."""

import importlib.util
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "board_games_two_player", Path(__file__).with_name("board-games-two-player.py")
)
bg = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bg)

START = bg.CHECKERS_START


class ValidPlayTests(unittest.TestCase):
    def test_start_position_moves_and_choose(self):
        moves = bg.ck_moves(START, "red")
        self.assertTrue(moves)
        src, landings = bg.ck_choose(START, "red")
        after = bg.ck_apply(START, (src, landings))
        self.assertEqual(len(after), 64)
        self.assertEqual(after[src], ".")

    def test_side_and_dirs(self):
        self.assertEqual(bg.ck_side("."), "")
        self.assertEqual(bg.ck_side("R"), "red")
        self.assertEqual(bg.ck_dirs("b"), [2, 3])
        self.assertEqual(bg.ck_dirs("B"), [0, 1, 2, 3])

    def test_path(self):
        self.assertEqual(bg.path(40, 40), "")
        self.assertEqual(bg.path(0, 9), "sd")


class BoundaryTests(unittest.TestCase):
    def assert_refused(self, fn, *args):
        with self.assertRaises(ValueError):
            fn(*args)

    def test_empty_and_malformed_cell(self):
        for cell in ("", "rr", "x", None, 1):
            self.assert_refused(bg.ck_side, cell)
            self.assert_refused(bg.ck_dirs, cell)
        self.assert_refused(bg.ck_dirs, ".")
        self.assert_refused(bg.ck_king_row, "", 0)

    def test_malformed_board_and_side(self):
        for board in (None, "short", "." * 63, "x" + "." * 63, ["."] * 64):
            self.assert_refused(bg.ck_moves, board, "red")
        for side in ("", "white", None, "RED"):
            self.assert_refused(bg.ck_moves, START, side)
            self.assert_refused(bg.ck_choose, START, side)

    def test_malformed_index_and_direction(self):
        for index in (-1, 64, True, "0", None, 1.5):
            self.assert_refused(bg.ck_step, index, 0)
            self.assert_refused(bg.path, index, 0)
            self.assert_refused(bg.path, 0, index)
        for direction in (-1, 4, True, "0", None):
            self.assert_refused(bg.ck_step, 27, direction)

    def test_malformed_segment_chains_and_apply(self):
        self.assert_refused(bg.ck_segment, "...", 0, 1, "r")
        self.assert_refused(bg.ck_segment, START, 40, 41, "b")  # wrong piece
        self.assert_refused(bg.ck_segment, START, 40, 42, "r")  # occupied
        self.assert_refused(bg.ck_chains, START, 27, "r")  # empty square
        self.assert_refused(bg.ck_apply, START, (40, []))
        self.assert_refused(bg.ck_apply, START, (40, [64]))
        self.assert_refused(bg.ck_apply, START, "nope")
        self.assert_refused(bg.ck_apply, START, (27, [18]))  # no piece at src

    def test_choose_with_no_moves(self):
        self.assert_refused(bg.ck_choose, "." * 64, "red")


if __name__ == "__main__":
    unittest.main()
