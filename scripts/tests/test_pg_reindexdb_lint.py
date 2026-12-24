import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import pg_reindexdb_lint as lint

GOOD = ["--all", "--concurrently", "--jobs=4", "-w"]


class ReindexdbLintTest(unittest.TestCase):
    def test_good_invocation_passes(self):
        self.assertEqual(lint.validate_reindexdb_args(GOOD, 100), [])

    def test_missing_concurrently_rejected(self):
        findings = lint.validate_reindexdb_args(["--all", "-w"], 100)
        self.assertTrue(any("concurrently" in f for f in findings))

    def test_jobs_at_or_above_max_connections_rejected(self):
        for jobs in ("100", "101"):
            args = ["--all", "--concurrently", "--jobs=" + jobs]
            findings = lint.validate_reindexdb_args(args, 100)
            self.assertTrue(
                any("below" in f for f in findings), jobs
            )

    def test_jobs_without_declared_bound_rejected(self):
        findings = lint.validate_reindexdb_args(GOOD)
        self.assertTrue(any("max_connections" in f for f in findings))

    def test_jobs_with_system_rejected(self):
        findings = lint.validate_reindexdb_args(
            ["--system", "--jobs=2"], 100
        )
        self.assertTrue(any("--system" in f for f in findings))

    def test_system_with_concurrently_rejected(self):
        findings = lint.validate_reindexdb_args(
            ["--system", "--concurrently"], 100
        )
        self.assertTrue(any("system catalogs" in f for f in findings))

    def test_password_prompt_and_bad_jobs_rejected(self):
        findings = lint.validate_reindexdb_args(
            ["--all", "--concurrently", "-W", "--jobs=many"], 100
        )
        self.assertTrue(any("prompt" in f for f in findings))
        self.assertTrue(any("not an integer" in f for f in findings))

    def test_script_audit_and_recommended_jobs(self):
        script = "#!/bin/sh\nreindexdb --all --concurrently -j 4 -w\n"
        self.assertEqual(lint.audit_script(script, 100), [])
        self.assertTrue(lint.audit_script("echo nothing", 100))
        self.assertEqual(lint.recommended_jobs(100), 8)
        self.assertEqual(lint.recommended_jobs(8), 2)
        self.assertLess(lint.recommended_jobs(3), 3)


if __name__ == "__main__":
    unittest.main()
