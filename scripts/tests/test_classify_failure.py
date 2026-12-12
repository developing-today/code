"""Contract tests for scripts/classify_failure.py (#2176 scout leg).

Each classification gets at least one fixture tail; rule ORDER is part
of the contract (quota/runner/network signals must beat a generic
failing-test summary printed by the same job).
"""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "classify_failure.py"
spec = importlib.util.spec_from_file_location("classify_failure", SCRIPT)
cf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cf)


def classify(text, job="basic: scripts-test (3.12)"):
    return cf.classify({job: text})


class QuotaOrSecretTests(unittest.TestCase):
    def test_bad_credentials(self):
        r = classify("Run gh api ...\nHttpError: Bad credentials\n")
        self.assertEqual(r["classification"], "quota-or-secret")
        self.assertEqual(r["route"], "escalate")
        self.assertTrue(r["evidence"])

    def test_missing_secret_names_detail(self):
        r = classify("Error: The secret JULES_API_KEY was not set in this repo\n")
        self.assertEqual(r["classification"], "quota-or-secret")
        self.assertIn("JULES_API_KEY", r["detail"])

    def test_rate_limit(self):
        r = classify("API rate limit exceeded for installation\n")
        self.assertEqual(r["classification"], "quota-or-secret")

    def test_echoed_run_script_secret_text_is_not_evidence(self):
        r = classify(
            '##[group]Run if [ -z \\"$TOKEN\\" ]; then\n'
            "  echo 'secret MISSING_TOKEN is not set'\n"
            "fi\n"
            "##[endgroup]\n"
            "checks skipped increased from 2 to 3\n"
            "test result: FAILED. 14 passed; 1 failed\n"
        )
        self.assertEqual(r["classification"], "real-regression")

    def test_executed_secret_error_after_run_group_is_evidence(self):
        r = classify(
            '##[group]Run if [ -z \\"$TOKEN\\" ]; then\n'
            "  echo 'secret MISSING_TOKEN is not set'\n"
            "fi\n"
            "##[endgroup]\n"
            "secret DEPLOY_TOKEN is not set in the environment\n"
        )
        self.assertEqual(r["classification"], "quota-or-secret")
        self.assertIn("DEPLOY_TOKEN", r["detail"])

    def test_quota_beats_test_failure_summary(self):
        r = classify("--- FAIL: TestThing\nBad credentials\n")
        self.assertEqual(r["classification"], "quota-or-secret")


class InfraRunnerTests(unittest.TestCase):
    def test_runner_shutdown(self):
        r = classify("The runner has received a shutdown signal.\n")
        self.assertEqual(r["classification"], "infra-runner")
        self.assertEqual(r["route"], "rerun")

    def test_no_space_left(self):
        r = classify("write /tmp/x: no space left on device\n")
        self.assertEqual(r["classification"], "infra-runner")

    def test_runner_beats_regression(self):
        r = classify("test result: FAILED\nThe runner has received a shutdown signal\n")
        self.assertEqual(r["classification"], "infra-runner")


class InfraNetworkTests(unittest.TestCase):
    def test_dns_failure(self):
        r = classify("curl: (6) Could not resolve host: registry.npmjs.org\n")
        self.assertEqual(r["classification"], "infra-network")
        self.assertEqual(r["route"], "rerun")

    def test_registry_502(self):
        r = classify(
            "error sending request for url (https://crates.io): 502 Bad Gateway\n"
        )
        self.assertEqual(r["classification"], "infra-network")


class FlakeSuspectTests(unittest.TestCase):
    def test_test_timeout(self):
        r = classify("panic: test timed out after 10m0s\n")
        self.assertEqual(r["classification"], "flake-suspect")
        self.assertEqual(r["route"], "rerun")

    def test_nix_flake_check_is_not_flake_suspect(self):
        # The bare word "flake" in "nix flake check" output is Nix
        # terminology, not an intermittency signal (Codex, PR #7806).
        r = classify(
            "+ nix flake check ./pkgs/id/ -L --keep-going\nerror[E0308]: mismatched types\n"
        )
        self.assertEqual(r["classification"], "real-regression")

    def test_nix_flake_check_opaque_failure_is_unknown(self):
        r = classify("+ nix flake check ./pkgs/id/\nsome opaque failure\n")
        self.assertEqual(r["classification"], "unknown")

    def test_flake_beats_plain_failure_word(self):
        r = classify("FAILURES:\nflaky: TestRetries timed out waiting for server\n")
        self.assertEqual(r["classification"], "flake-suspect")


class RealRegressionTests(unittest.TestCase):
    def test_go_test_failure(self):
        r = classify("=== RUN TestParse\n--- FAIL: TestParse (0.01s)\nFAIL\n")
        self.assertEqual(r["classification"], "real-regression")
        self.assertEqual(r["route"], "fix")

    def test_rust_test_result(self):
        r = classify("test result: FAILED. 3 passed; 1 failed\n")
        self.assertEqual(r["classification"], "real-regression")

    def test_compile_error(self):
        r = classify("error[E0308]: mismatched types\n")
        self.assertEqual(r["classification"], "real-regression")


class UnknownAndShapeTests(unittest.TestCase):
    def test_unknown_fallback(self):
        r = classify("some opaque failure\nsecond line\n")
        self.assertEqual(r["classification"], "unknown")
        self.assertEqual(r["route"], "fix")
        self.assertTrue(r["evidence"])  # last lines still carried

    def test_evidence_capped_at_five(self):
        logs = {f"job{i}": "Bad credentials\n" for i in range(9)}
        r = cf.classify(logs)
        self.assertLessEqual(len(r["evidence"]), 5)

    def test_tail_only(self):
        # A quota signal older than the tail window must not classify.
        text = "Bad credentials\n" + ("noise line\n" * 500)
        r = cf.classify({"job": text}, tail=50)
        self.assertEqual(r["classification"], "unknown")

    def test_empty_log_is_unknown(self):
        r = classify("")
        self.assertEqual(r["classification"], "unknown")
        self.assertEqual(r["evidence"], [])


if __name__ == "__main__":
    unittest.main()


class CompilerPrecedenceTests(unittest.TestCase):
    def test_compiler_error_beats_test_timeout(self):
        r = classify(
            "panic: test timed out after 10m0s\nerror[E0308]: mismatched types\n"
        )
        self.assertEqual(r["classification"], "real-regression")
        self.assertEqual(r["route"], "fix")

    def test_timeout_without_compiler_error_stays_flake(self):
        r = classify("panic: test timed out after 10m0s\n")
        self.assertEqual(r["classification"], "flake-suspect")


class TailLinesTests(unittest.TestCase):
    def test_zero_tail_is_empty(self):
        self.assertEqual(cf.tail_lines("a\nb\nc", 0), [])


class BoundaryHardeningTests(unittest.TestCase):
    """#23836: boundary input must not drop jobs or vacuously classify."""

    def _run(self, argv):
        import contextlib
        import io

        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                rc = cf.main(argv)
        except SystemExit as exc:  # argparse usage errors
            rc = exc.code
        return rc, out.getvalue(), err.getvalue()

    def test_same_stem_logs_refused_not_overwritten(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            a = Path(tmp) / "a"
            b = Path(tmp) / "b"
            a.mkdir()
            b.mkdir()
            (a / "job.log").write_text("error[E0308]: mismatched types\n")
            (b / "job.log").write_text("all good\n")
            rc, out, err = self._run([str(a / "job.log"), str(b / "job.log")])
            self.assertEqual(rc, 2)
            self.assertIn("refusing to drop one", err)
            self.assertNotIn("unknown", out)

    def test_zero_and_duplicate_tail_lines_are_usage_errors(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "job.log"
            log.write_text("error[E0308]: mismatched types\n")
            for argv in (
                ["--tail-lines", "0", str(log)],
                ["--tail-lines", "-5", str(log)],
                ["--tail-lines", "400", "--tail-lines", "0", str(log)],
                ["--tail", "1", str(log)],
                ["--help", "--nope"],
            ):
                rc, _, _ = self._run(argv)
                self.assertEqual(rc, 2, argv)

    def test_missing_logs_dir_not_silently_ignored(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "job.log"
            log.write_text("all good\n")
            rc, _, err = self._run(
                ["--logs-dir", str(Path(tmp) / "nope"), str(log)]
            )
            self.assertEqual(rc, 2)
            self.assertIn("not an existing directory", err)

    def test_malformed_and_duplicate_manifest_rows_refused(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "job.log"
            log.write_text("all good\n")
            for manifest_text in (
                "job\tFirst\njob\tSecond\n",
                "no-tab-row\n",
                "job\t\n",
            ):
                manifest = Path(tmp) / "man.tsv"
                manifest.write_text(manifest_text)
                rc, _, _ = self._run(
                    ["--jobs-manifest", str(manifest), str(log)]
                )
                self.assertEqual(rc, 2, manifest_text)

    def test_fifo_log_refused_promptly(self):
        import os
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            fifo = Path(tmp) / "job.log"
            os.mkfifo(fifo)
            rc, _, err = self._run([str(fifo)])
            self.assertEqual(rc, 2)
            self.assertIn("not a regular file", err)
