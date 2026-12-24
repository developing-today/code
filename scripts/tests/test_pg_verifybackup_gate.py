"""pg_verifybackup gate tests (#27012)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_verifybackup_gate.py"
spec = importlib.util.spec_from_file_location("pg_verifybackup_gate", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
G = mod.GateConfig
F = mod.FixtureOutcome


def good(**kw):
    base = dict(
        server_major=17,
        verifier_major=17,
        drill_host="drill.internal",
        production_host="db.internal",
        drill_smoke_query="SELECT 1",
    )
    base.update(kw)
    return G(**base)


class PgVerifybackupGateTest(unittest.TestCase):
    def test_sound_gate_passes_and_command_is_strict(self):
        cfg = good()
        self.assertEqual(mod.validate_config(cfg), [])
        cmd = mod.build_command(cfg, "/backups/base")
        self.assertIn("--exit-on-error", cmd)
        self.assertNotIn("--skip-checksums", cmd)
        self.assertNotIn("--no-parse-wal", cmd)
        self.assertEqual(cmd[-1], "/backups/base")

    def test_version_mismatch_flagged(self):
        findings = mod.validate_config(good(verifier_major=16))
        self.assertTrue(any("version-matched" in f for f in findings))

    def test_skip_checksums_and_no_wal_flagged(self):
        findings = mod.validate_config(good(skip_checksums=True, parse_wal=False))
        self.assertTrue(any("skip-checksums" in f for f in findings))
        self.assertTrue(any("no-parse-wal" in f for f in findings))

    def test_tar_format_accepted_unknown_rejected(self):
        self.assertEqual(mod.validate_config(good(backup_format="tar")), [])
        findings = mod.validate_config(good(backup_format="zip"))
        self.assertTrue(any("format" in f for f in findings))

    def test_drill_on_production_host_flagged(self):
        findings = mod.validate_config(good(drill_host="db.internal"))
        self.assertTrue(any("isolation" in f for f in findings))

    def test_drill_without_smoke_query_flagged(self):
        findings = mod.validate_config(good(drill_smoke_query="  "))
        self.assertTrue(any("smoke query" in f for f in findings))

    def test_fixture_matrix_both_directions(self):
        outcomes = [
            F("valid-plain", False, 0),
            F("corrupt-tar", True, 1, "checksum mismatch"),
        ]
        self.assertEqual(mod.check_fixture_matrix(outcomes), [])

    def test_corrupt_fixture_passing_is_a_finding(self):
        outcomes = [F("valid", False, 0), F("corrupt", True, 0)]
        findings = mod.check_fixture_matrix(outcomes)
        self.assertTrue(any("PASSED" in f for f in findings))

    def test_missing_corrupt_fixture_is_a_finding(self):
        findings = mod.check_fixture_matrix([F("valid", False, 0)])
        self.assertTrue(any("never been seen to fail" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
