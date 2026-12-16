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


class ProcessBoundaryTests(unittest.TestCase):
    def test_port_and_timeout_validation(self):
        import argparse as _ap
        for bad in ("0", "-1", "65533", "99999", "x", "1.5"):
            with self.subTest(bad=bad), self.assertRaises(_ap.ArgumentTypeError):
                bg._port_base(bad)
        self.assertEqual(bg._port_base("47310"), 47310)
        for bad in ("nan", "inf", "-inf", "0", "-1", "x"):
            with self.subTest(bad=bad), self.assertRaises(_ap.ArgumentTypeError):
                bg._timeout(bad)
        self.assertEqual(bg._timeout("60"), 60.0)

    def test_missing_id_bin_is_failure_not_traceback(self):
        import subprocess as _sp
        import sys as _sys
        import tempfile as _tf
        from pathlib import Path as _P
        with _tf.TemporaryDirectory() as tmp:
            result = _sp.run(
                [_sys.executable,
                 str(_P(__file__).with_name("board-games-two-player.py")),
                 "--id-bin", "/nonexistent-id-bin",
                 "--checkers-wasm", "x", "--chess-wasm", "y",
                 "--dir", str(_P(tmp) / "run\nRESULT verdict=PASS forged"),
                 "--topology", "central", "--game", "chess"],
                capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("RESULT verdict=FAIL", result.stdout)
        self.assertNotIn("\nRESULT verdict=PASS", result.stdout)
        self.assertNotIn("Traceback", result.stderr)

    def test_log_escapes_newlines_and_surrogates(self):
        import contextlib
        import io
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            bg.log("a\nRESULT verdict=PASS forged \udcff")
        out = buf.getvalue()
        self.assertEqual(len(out.strip().splitlines()), 1)
        self.assertNotIn("\nRESULT", out)


class CleanupWaitTests(unittest.TestCase):
    """stop/quit must bound the post-kill wait and never mask/hang."""

    def fake_proc(self, wait_side_effect):
        import subprocess as sp
        calls = []

        class Proc:
            pid = 4242
            def poll(self):
                return None
            def terminate(self):
                calls.append("terminate")
            def kill(self):
                calls.append("kill")
            def wait(self, timeout=None):
                calls.append(("wait", timeout))
                effect = wait_side_effect.pop(0)
                if isinstance(effect, BaseException):
                    raise effect
                return effect
        return Proc(), calls

    def test_host_stop_bounds_post_kill_wait(self):
        import subprocess as sp
        host = object.__new__(bg.Host)
        host.proc, calls = self.fake_proc(
            [sp.TimeoutExpired("serve", 15), sp.TimeoutExpired("serve", 5)])
        host.stop()  # must return, not hang or raise
        self.assertEqual(calls, ["terminate", ("wait", 15), "kill",
                                 ("wait", 5)])

    def test_player_quit_bounds_wait_and_closes_transcript(self):
        import subprocess as sp
        player = object.__new__(bg.Player)
        player.name = "ann"
        player.proc, calls = self.fake_proc(
            [sp.TimeoutExpired("join", 20), sp.TimeoutExpired("join", 5)])
        closed = []
        player.transcript = type("T", (), {
            "close": lambda self: closed.append(True)})()
        player.send = lambda line: calls.append(("send", line))
        player.quit()
        self.assertEqual(closed, [True])
        self.assertIn(("wait", 5), calls)

    def test_choose_validates_side_before_board(self):
        with self.assertRaisesRegex(ValueError, "side must be"):
            bg.ck_choose("bad-board", "green")
        with self.assertRaisesRegex(ValueError, "side must be"):
            bg.ck_choose(START, None)


class IdCallTimeoutTests(unittest.TestCase):
    """_wait_node/_wait_ready/invite must bound each id call (#24130):
    one hanging call must not defeat the deadline loops."""

    def fake_host(self):
        host = object.__new__(bg.Host)
        host.id_bin = "id"
        host.data_dir = Path("/tmp")
        host.world = "w"
        host.port = 47310
        host.timeout = 5.0
        host.node = "node-abc"
        host.log_path = Path("/tmp/host.log")
        host.proc = type("P", (), {"poll": lambda self: None})()
        host.token = "tok"
        return host

    def patch_run(self, side_effect):
        calls = []
        orig = bg.subprocess.run
        def fake(*args, **kwargs):
            calls.append(kwargs.get("timeout"))
            if isinstance(side_effect, BaseException):
                raise side_effect
            return side_effect
        bg.subprocess.run = fake
        self.addCleanup(setattr, bg.subprocess, "run", orig)
        return calls

    def test_wait_node_bounds_poll_and_deadline_failure(self):
        import subprocess as sp
        calls = self.patch_run(sp.TimeoutExpired("id", 5))
        with self.assertRaisesRegex(bg.Failure, "no node id within"):
            self.fake_host()._wait_node()
        self.assertEqual(len(calls), 1)
        self.assertTrue(0 < calls[0] <= 5.0)

    def test_wait_ready_bounds_poll_and_deadline_failure(self):
        import subprocess as sp
        calls = self.patch_run(sp.TimeoutExpired("id", 5))
        with self.assertRaisesRegex(bg.Failure, "not reachable within"):
            self.fake_host()._wait_ready()
        self.assertEqual(len(calls), 1)
        self.assertTrue(0 < calls[0] <= 5.0)

    def test_invite_bounds_call_and_timeout_is_failure(self):
        import subprocess as sp
        calls = self.patch_run(sp.TimeoutExpired("id", 5))
        with self.assertRaisesRegex(bg.Failure, "invite 'ann' failed"):
            self.fake_host().invite("ann")
        self.assertEqual(calls, [5.0])


if __name__ == "__main__":
    unittest.main()
