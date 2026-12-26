import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pg_recvlogical_guard as g

GOOD = [
    "pg_recvlogical",
    "-d",
    "app",
    "--slot=cdc",
    "--start",
    "--fsync-interval=10",
    "-f",
    "/var/lib/cdc/out.json",
]


class RecvlogicalGuardTest(unittest.TestCase):
    def test_good_invocation(self):
        self.assertEqual(g.lint_argv(GOOD), [])

    def test_zero_fsync_flagged(self):
        argv = [a.replace("=10", "=0") for a in GOOD]
        self.assertTrue(any("fsync-interval=0" in f for f in g.lint_argv(argv)))

    def test_missing_fsync_flagged(self):
        argv = [a for a in GOOD if "fsync" not in a]
        self.assertTrue(any("no explicit" in f for f in g.lint_argv(argv)))

    def test_wide_interval_flagged(self):
        argv = [a.replace("=10", "=3600") for a in GOOD]
        self.assertTrue(any("loss window" in f for f in g.lint_argv(argv)))

    def test_space_separated_value(self):
        argv = ["pg_recvlogical", "--slot", "cdc", "--fsync-interval", "0"]
        self.assertTrue(any("fsync-interval=0" in f for f in g.lint_argv(argv)))

    def test_stdout_file_flagged(self):
        argv = GOOD[:-1] + ["-"]
        self.assertTrue(any("stdout" in f for f in g.lint_argv(argv)))

    def test_runbook_scan(self):
        text = (
            "# pg_recvlogical --fsync-interval=0 (example of bad)\n"
            "pg_recvlogical -d app --slot=cdc --start "
            "--fsync-interval=0 -f out.json\n"
        )
        findings = g.lint_runbook(text)
        self.assertEqual(len(findings), 1)
        self.assertIn("line 2", findings[0])

    def test_create_slot_no_loop(self):
        argv = GOOD + ["--create-slot", "--no-loop"]
        self.assertTrue(any("retain WAL" in f for f in g.lint_argv(argv)))


if __name__ == "__main__":
    unittest.main()
