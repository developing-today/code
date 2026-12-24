import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import pg_cluster_bootstrap_audit as audit

GOOD = [
    "--data-checksums",
    "--encoding=UTF8",
    "--locale-provider=icu",
    "--icu-locale=en-US",
    "--wal-segsize=64",
    "-D",
    "/var/lib/postgresql/data",
]


class InitdbArgsTest(unittest.TestCase):
    def test_good_args_pass(self):
        self.assertEqual(audit.validate_initdb_args(GOOD), [])

    def test_missing_everything_reports_each_gap(self):
        findings = audit.validate_initdb_args(["-D", "/data"])
        self.assertEqual(len(findings), 4)

    def test_no_data_checksums_opt_out_rejected(self):
        args = ["--no-data-checksums"] + GOOD[1:]
        findings = audit.validate_initdb_args(args)
        self.assertTrue(any("data-checksums" in f for f in findings))

    def test_non_utf8_encoding_rejected(self):
        args = [a.replace("UTF8", "LATIN1") for a in GOOD]
        findings = audit.validate_initdb_args(args)
        self.assertTrue(any("UTF8" in f for f in findings))

    def test_libc_provider_and_missing_icu_locale_rejected(self):
        libc = [a.replace("=icu", "=libc") for a in GOOD]
        self.assertTrue(
            any("icu" in f for f in audit.validate_initdb_args(libc))
        )
        no_locale = [a for a in GOOD if not a.startswith("--icu-locale")]
        self.assertTrue(
            any("icu-locale" in f for f in audit.validate_initdb_args(no_locale))
        )

    def test_wal_segsize_must_be_power_of_two_in_range(self):
        for bad in ("0", "3", "2048", "lots"):
            args = [a.replace("=64", "=" + bad) for a in GOOD]
            self.assertTrue(
                audit.validate_initdb_args(args), "wal-segsize " + bad
            )

    def test_template_audit_finds_and_checks_initdb(self):
        text = "#!/bin/sh\nexec /usr/lib/postgresql/initdb " + " ".join(GOOD)
        self.assertEqual(audit.audit_template(text), [])
        self.assertTrue(audit.audit_template("echo no bootstrap here"))

    def test_legacy_plan_ordering(self):
        plan = audit.legacy_enablement_plan("/data")
        self.assertEqual(audit.validate_enablement_plan(plan), [])
        shuffled = [plan[1], plan[0], plan[3], plan[2]]
        self.assertTrue(audit.validate_enablement_plan(shuffled))
        self.assertTrue(
            audit.validate_enablement_plan(["stop-server", "start-server"])
        )


if __name__ == "__main__":
    unittest.main()
