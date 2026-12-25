import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import grant_vesting_reconcile as gvr
import holepunch_evidence as hpe
import opencode_rev_align as ora
import telemetry_adoption as ta


class HolepunchEvidence(unittest.TestCase):
    def test_emulated_direct_never_counts_as_real(self):
        v = hpe.classify(hpe.Result("c2", "emulated", "direct", qad_label="qad-a"))
        self.assertEqual(v["claim"], "emulated-only")
        self.assertFalse(v["counts_toward_real_network"])

    def test_real_direct_counts(self):
        s = hpe.summarize(
            [
                hpe.Result("emu", "emulated", "direct", qad_label="q"),
                hpe.Result("phone", "real-network", "direct", qad_label="q"),
            ]
        )
        self.assertTrue(s["real_network_proven"])
        self.assertEqual(s["emulated_only"], ["emu"])

    def test_relay_and_missing_qad(self):
        self.assertEqual(
            hpe.classify(hpe.Result("r", "real-network", "relay", qad_label="q"))[
                "claim"
            ],
            "relay-fallback-only",
        )
        v = hpe.classify(hpe.Result("x", "real-network", "direct"))
        self.assertEqual(v["claim"], "incomplete-evidence")
        self.assertFalse(v["counts_toward_real_network"])

    def test_bad_venue_rejected(self):
        with self.assertRaises(ValueError):
            hpe.Result("x", "lab", "direct", qad_label="q")


class OpencodeRevAlign(unittest.TestCase):
    def test_aligned(self):
        v = ora.classify(
            {"laptop-service": "abc", "laptop-cli": "abc", "sandbox-cli": "abc"}
        )
        self.assertEqual(v["verdict"], "aligned")
        self.assertEqual(v["stale"], [])

    def test_drift_names_stale_surface(self):
        v = ora.classify(
            {"laptop-service": "abc", "laptop-cli": "abc", "sandbox-cli": "old"}
        )
        self.assertEqual(v["verdict"], "drift")
        self.assertEqual(v["stale"], ["sandbox-cli"])
        self.assertEqual(v["majority_rev"], "abc")

    def test_unknown_rev_is_unverified_not_aligned(self):
        v = ora.classify(
            {"laptop-service": "abc", "laptop-cli": "abc", "sandbox-cli": None}
        )
        self.assertEqual(v["verdict"], "unverified")
        self.assertEqual(v["unknown"], ["sandbox-cli"])

    def test_tie_has_no_majority(self):
        v = ora.classify({"laptop-service": "a", "laptop-cli": "b"})
        self.assertEqual(v["verdict"], "drift")
        self.assertIsNone(v["majority_rev"])
        self.assertEqual(v["stale"], [])


class GrantVestingReconcile(unittest.TestCase):
    def setUp(self):
        self.grant = gvr.Grant("g1", total=1200, start=0, cliff=300, end=1200)

    def test_cliff_then_linear_then_full(self):
        self.assertEqual(gvr.vested(self.grant, 299), 0)
        self.assertEqual(gvr.vested(self.grant, 300), 300)
        self.assertEqual(gvr.vested(self.grant, 600), 600)
        self.assertEqual(gvr.vested(self.grant, 9999), 1200)

    def test_agreeing_ledger_no_alarm(self):
        v = gvr.reconcile([self.grant], at=600, ledger_vested={"g1": 600})
        self.assertFalse(v["alarm"])

    def test_any_drift_alarms(self):
        v = gvr.reconcile([self.grant], at=600, ledger_vested={"g1": 601})
        self.assertTrue(v["alarm"])
        self.assertEqual(v["drift"], {"g1": 1})

    def test_missing_and_unknown_alarm(self):
        v = gvr.reconcile([self.grant], at=600, ledger_vested={"ghost": 5})
        self.assertTrue(v["alarm"])
        self.assertEqual(v["missing_from_ledger"], ["g1"])
        self.assertEqual(v["unknown_in_ledger"], ["ghost"])


class TelemetryAdoption(unittest.TestCase):
    def full(self, task):
        return {"task": task, "pool": "p", "model": "m", "effort": "s", "cost": 1}

    def test_all_fields_adopted(self):
        v = ta.classify([self.full("a"), self.full("b")])
        self.assertEqual(v["verdict"], "adopted")
        self.assertEqual(v["rate"], 1.0)

    def test_partial_record_is_incomplete(self):
        bad = self.full("b")
        del bad["cost"]
        v = ta.classify([self.full("a"), bad])
        self.assertEqual(v["verdict"], "below-threshold")
        self.assertEqual(v["missing"], {"cost": 1})
        self.assertEqual(v["incomplete"], ["b"])

    def test_empty_batch_unverified(self):
        v = ta.classify([])
        self.assertEqual(v["verdict"], "unverified")
        self.assertIsNone(v["rate"])

    def test_empty_string_counts_as_missing(self):
        bad = self.full("a")
        bad["pool"] = ""
        self.assertEqual(ta.classify([bad])["missing"], {"pool": 1})


if __name__ == "__main__":
    unittest.main()
