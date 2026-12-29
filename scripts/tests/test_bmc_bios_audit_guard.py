import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from bmc_bios_audit_guard import evaluate, self_check


def codes(r):
    return {f["code"] for f in evaluate(r)}


def machine(**kw):
    base = {
        "name": "node-1",
        "bmc_ip": "10.0.0.11",
        "bios_firmware": "2.1",
        "bmc_firmware": "1.4",
        "access_method": "redfish",
        "settings_hash": "abc",
        "divergences": [],
    }
    base.update(kw)
    return base


def record(**kw):
    base = {
        "golden_profile_ref": "cluster/golden.yaml",
        "golden_settings_hash": "abc",
        "reappliable_config_ref": "cluster/bmc.yaml",
        "reverification": {
            "cadence": "weekly",
            "drift_report_destination": "issue #1811",
        },
        "machines": [machine()],
    }
    base.update(kw)
    return base


class T(unittest.TestCase):
    def test_clean_and_self_check(self):
        self.assertEqual(evaluate(record()), [])
        self.assertTrue(self_check())

    def test_missing_golden_and_config(self):
        r = record(golden_profile_ref="tbd", reappliable_config_ref=None)
        self.assertEqual(
            codes(r), {"audit-no-golden-profile", "audit-no-reappliable-config"}
        )

    def test_machine_fields_and_duplicate_ip(self):
        r = record(machines=[machine(bios_firmware="unknown"), machine(name="node-2")])
        self.assertEqual(
            codes(r), {"audit-machine-no-bios-firmware", "audit-duplicate-bmc-ip"}
        )

    def test_screenshot_needs_evidence(self):
        r = record(machines=[machine(access_method="kvm-screenshot")])
        self.assertEqual(codes(r), {"audit-screenshot-without-evidence"})
        r["machines"][0]["screenshot_evidence"] = "shots/node-1.png"
        self.assertEqual(evaluate(r), [])

    def test_unknown_access_method(self):
        r = record(machines=[machine(access_method="ssh")])
        self.assertEqual(codes(r), {"audit-unknown-access-method"})

    def test_divergence_disposition(self):
        r = record(
            machines=[
                machine(divergences=[{"setting": "smt", "disposition": "ignored"}])
            ]
        )
        self.assertEqual(codes(r), {"audit-divergence-undispositioned"})

    def test_settings_differ_unexplained_and_schedule(self):
        r = record(machines=[machine(settings_hash="zzz")], reverification={})
        self.assertEqual(
            codes(r),
            {
                "audit-settings-differ-unexplained",
                "audit-no-reverification-cadence",
                "audit-no-drift-report-destination",
            },
        )


if __name__ == "__main__":
    unittest.main()
