import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from grant_lifecycle_gate import (
    attestation_decision,
    clawback_plan,
    fifo_offsets,
    registration_decision,
    validate_transition,
)


class GrantLifecycleGateTest(unittest.TestCase):
    def test_registration_pending_hold_snapshots_window(self):
        decision = registration_decision(
            fingerprint_seen=False,
            publisher_revoked=False,
            window_config={"hold_seconds": 60, "source": "store"},
        )
        self.assertEqual(decision["state"], "PendingHold")
        self.assertEqual(decision["window_snapshot"]["source"], "store")

    def test_registration_rejects_duplicate_revoked_and_unconfigured(self):
        self.assertEqual(
            registration_decision(
                fingerprint_seen=True,
                publisher_revoked=False,
                window_config={"hold_seconds": 1},
            )["state"],
            "Rejected",
        )
        self.assertEqual(
            registration_decision(
                fingerprint_seen=False,
                publisher_revoked=True,
                window_config={"hold_seconds": 1},
            )["state"],
            "Rejected",
        )
        self.assertEqual(
            registration_decision(
                fingerprint_seen=False, publisher_revoked=False, window_config=None
            )["state"],
            "Rejected",
        )

    def test_active_blocked_without_clawback_engine(self):
        findings = validate_transition(
            "PendingHold",
            "Active",
            {
                "pending_transfer_posted": True,
                "revocation_policy_snapshot": {"version": 1},
                "resolved_open_parameters": {"OP-2"},
            },
        )
        self.assertTrue(any("clawback/debt" in item for item in findings))

    def test_active_allowed_only_with_all_gates(self):
        findings = validate_transition(
            "PendingHold",
            "Active",
            {
                "clawback_engine_ready": True,
                "pending_transfer_posted": True,
                "revocation_policy_snapshot": {"version": 1},
                "resolved_open_parameters": {"OP-2"},
            },
        )
        self.assertEqual(findings, [])

    def test_unresolved_open_parameter_fails_closed(self):
        findings = validate_transition(
            "PendingHold",
            "Active",
            {
                "clawback_engine_ready": True,
                "pending_transfer_posted": True,
                "revocation_policy_snapshot": {"version": 1},
                "required_open_parameters": {"OP-2", "OP-5"},
                "resolved_open_parameters": {"OP-2"},
            },
        )
        self.assertTrue(any("OP-5" in item for item in findings))

    def test_attestation_idempotent_and_authenticated(self):
        seen = {("store", "evt-1")}
        duplicate = attestation_decision(
            authenticated=True,
            event_type="refund",
            source="store",
            external_ref="evt-1",
            seen=seen,
        )
        self.assertTrue(duplicate["duplicate"])
        rejected = attestation_decision(
            authenticated=False,
            event_type="refund",
            source="store",
            external_ref="evt-2",
            seen=seen,
        )
        self.assertFalse(rejected["accepted"])

    def test_clawback_shortfall_and_fifo_offsets(self):
        plan = clawback_plan(
            amount_outstanding=100, available_balance=30, existing_debt=5
        )
        self.assertEqual(plan["recovered_now"], 30)
        self.assertEqual(plan["debt_after"], 75)
        self.assertTrue(plan["suspend_new_grants"])
        offsets = fifo_offsets(
            [
                {"id": "new", "amount": 50, "created_order": 2},
                {"id": "old", "amount": 40, "created_order": 1},
            ],
            60,
        )
        self.assertEqual(
            [(item["id"], item["applied"], item["remaining"]) for item in offsets],
            [("old", 40, 0), ("new", 20, 30)],
        )


if __name__ == "__main__":
    unittest.main()
