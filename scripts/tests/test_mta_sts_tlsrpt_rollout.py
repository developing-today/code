import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mta_sts_tlsrpt_rollout import (
    MtaStsError,
    audit,
    parse_policy,
    parse_txt,
    promotion_gate,
)

TXT = "v=STSv1; id=2026122401"
RPT = "v=TLSRPTv1; rua=mailto:tlsrpt@example.com"
POLICY = (
    "version: STSv1\nmode: testing\n"
    "mx: mail.example.com\nmx: *.example.net\n"
    "max_age: 86400\n"
)


def gate(**over):
    kw = dict(
        tlsrpt_present=True,
        testing_days=14,
        failure_rate=0.0,
        policy_changed=True,
        old_id="2026120101",
        new_id="2026122401",
    )
    kw.update(over)
    return promotion_gate("testing", "enforce", **kw)


class MtaStsTests(unittest.TestCase):
    def test_testing_rollout_clean(self):
        self.assertEqual(audit(TXT, RPT, POLICY), [])

    def test_txt_version_and_id(self):
        got = audit("v=STSv2; id=bad id!", RPT, POLICY)
        self.assertIn("mta-sts-txt-version", got)
        self.assertIn("mta-sts-txt-id-invalid", got)

    def test_tlsrpt_missing_and_rua(self):
        self.assertIn("tlsrpt-missing", audit(TXT, None, POLICY))
        self.assertIn(
            "tlsrpt-rua-invalid", audit(TXT, "v=TLSRPTv1; rua=ftp://x", POLICY)
        )
        self.assertEqual(
            audit(TXT, "v=TLSRPTv1; rua=https://example.com/rpt", POLICY), []
        )

    def test_policy_mode_mx_max_age(self):
        got = audit(TXT, RPT, "version: STSv1\nmode: strict\nmax_age: 60\n")
        self.assertIn("mta-sts-policy-mode-invalid", got)
        self.assertIn("mta-sts-max-age-out-of-range", got)
        got = audit(
            TXT,
            RPT,
            "version: STSv1\nmode: enforce\nmx: mail.*.example.com\nmax_age: 86400\n",
        )
        self.assertIn("mta-sts-mx-pattern-invalid", got)
        self.assertIn("mta-sts-enforce-max-age-too-short", got)
        self.assertIn(
            "mta-sts-no-mx-patterns",
            audit(TXT, RPT, "version: STSv1\nmode: testing\nmax_age: 86400\n"),
        )

    def test_parse_errors(self):
        with self.assertRaises(MtaStsError):
            parse_txt("vSTSv1")
        with self.assertRaises(MtaStsError):
            parse_policy("mode testing")
        self.assertEqual(
            parse_policy(POLICY)["mx"], ["mail.example.com", "*.example.net"]
        )

    def test_promotion_happy_path(self):
        self.assertEqual(gate(), [])

    def test_promotion_blockers(self):
        self.assertIn("mta-sts-enforce-without-tlsrpt", gate(tlsrpt_present=False))
        self.assertIn("mta-sts-testing-period-too-short", gate(testing_days=2))
        self.assertIn("mta-sts-testing-failures-unresolved", gate(failure_rate=0.2))
        self.assertIn("mta-sts-id-not-rotated", gate(new_id="2026120101"))
        self.assertIn(
            "mta-sts-enforce-without-testing",
            promotion_gate(
                "none",
                "enforce",
                tlsrpt_present=True,
                testing_days=30,
                failure_rate=0.0,
                policy_changed=False,
                old_id="a1",
                new_id="a1",
            ),
        )

    def test_optout_mode_none(self):
        self.assertEqual(
            promotion_gate(
                "enforce",
                "none",
                tlsrpt_present=True,
                testing_days=0,
                failure_rate=0.0,
                policy_changed=True,
                old_id="a1",
                new_id="a2",
            ),
            [],
        )
        self.assertIn(
            "mta-sts-optout-without-tlsrpt",
            promotion_gate(
                "enforce",
                "none",
                tlsrpt_present=False,
                testing_days=0,
                failure_rate=0.0,
                policy_changed=True,
                old_id="a1",
                new_id="a2",
            ),
        )


if __name__ == "__main__":
    unittest.main()
