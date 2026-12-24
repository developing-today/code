import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from android_client_policy import (
    dependency_graph_findings, hosting_verdict, identity_storage_plan,
    journal_event_state, presence_plan, provider_actuation,
    release_channel_plan)

class T(unittest.TestCase):
    def test_client_only_dependency_graph(self):
        self.assertEqual(
            dependency_graph_findings(["id-client", "tokio"]), ())
        findings = dependency_graph_findings(["wasmtime", "axum", "ssh"])
        self.assertEqual(len(findings), 3)
    def test_identity_storage_hardware_or_envelope(self):
        self.assertEqual(identity_storage_plan(True)["storage"],
                         "hardware-backed")
        plan = identity_storage_plan(False)
        self.assertEqual(plan["storage"], "encrypted-key-envelope")
        self.assertTrue(plan["ok"])
        bad = identity_storage_plan(True, backup_excluded=False,
                                    zeroization=False)
        self.assertFalse(bad["ok"])
        self.assertEqual(len(bad["findings"]), 2)
    def test_journal_never_committed_before_authority(self):
        self.assertEqual(journal_event_state(False), "pending")
        self.assertEqual(journal_event_state(True), "committed")
        self.assertEqual(journal_event_state(False, interrupted=True),
                         "pending_interrupted")
        self.assertEqual(journal_event_state(False, storage_full=True),
                         "pending_storage_full")
    def test_provider_two_gate_foreground_only(self):
        self.assertTrue(provider_actuation(True, True, True)["allowed"])
        self.assertFalse(provider_actuation(True, False, True)["allowed"])
        self.assertFalse(provider_actuation(False, True, True)["allowed"])
        self.assertFalse(provider_actuation(True, True, False)["allowed"])
    def test_provider_revoke_suspend_and_projection(self):
        self.assertFalse(provider_actuation(
            True, True, True, revoked=True)["allowed"])
        self.assertFalse(provider_actuation(
            True, True, True, suspended=True)["allowed"])
        verdict = provider_actuation(True, True, True,
                                     via_appfunctions_projection=True)
        self.assertTrue(verdict["allowed"])
        self.assertTrue(verdict["projection_only"])
        self.assertEqual(verdict["authority"],
                         "id-grant+android-permission")
    def test_presence_honest_no_unapproved_push(self):
        self.assertTrue(presence_plan()["ok"])
        self.assertFalse(presence_plan(push_service=True)["ok"])
        self.assertTrue(presence_plan(push_service=True,
                                      push_approved=True)["ok"])
        self.assertFalse(presence_plan(
            guaranteed_background_wake=True)["ok"])
    def test_release_lineage_and_hosting_boundary(self):
        self.assertTrue(release_channel_plan("key-a", "key-a")["ok"])
        self.assertFalse(release_channel_plan("key-a", "key-b")["ok"])
        self.assertTrue(release_channel_plan(
            "key-a", "key-b", migration_decision="recorded")["ok"])
        self.assertFalse(hosting_verdict(True)["allowed"])
        self.assertTrue(hosting_verdict(False)["allowed"])

if __name__ == "__main__":
    unittest.main()
