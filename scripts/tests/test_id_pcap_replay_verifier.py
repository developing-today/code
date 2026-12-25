import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_pcap_replay_verifier import (
    PhaseCapture,
    Receipt,
    ReplayScope,
    validate_capture,
    validate_receipts,
    verify_replay,
)

D = "a" * 64


class T(unittest.TestCase):
    def cap(self, **kw):
        base = dict(
            phase_id="p1",
            input_commitment=D,
            dep_commitment=D,
            output_commitment=D,
            prev_receipt_cid=None,
        )
        base.update(kw)
        return PhaseCapture(**base)

    def test_valid_capture(self):
        self.assertEqual(validate_capture(self.cap(), None), [])

    def test_bad_digest_named(self):
        findings = validate_capture(self.cap(input_commitment="xyz"), None)
        self.assertEqual(len(findings), 1)

    def test_chain_mismatch(self):
        self.assertTrue(validate_capture(self.cap(), "cid-prev"))
        cap = self.cap(prev_receipt_cid="cid-prev")
        self.assertEqual(validate_capture(cap, "cid-prev"), [])

    def test_credential_field_refused(self):
        cap = self.cap(fields=(("token", "x"), ("note", "y")))
        findings = validate_capture(cap, None)
        self.assertEqual(len(findings), 1)
        self.assertIn("strip before capture", findings[0])

    def test_receipts_ok(self):
        receipts = [
            Receipt("p1", "gatherer_witness", "g", "c1"),
            Receipt("p1", "compute_verifier", "v", "c2"),
        ]
        self.assertEqual(validate_receipts("p1", receipts), [])

    def test_receipts_same_signer_refused(self):
        receipts = [
            Receipt("p1", "gatherer_witness", "g", "c1"),
            Receipt("p1", "compute_verifier", "g", "c2"),
        ]
        self.assertTrue(validate_receipts("p1", receipts))

    def test_receipts_missing_role(self):
        receipts = [Receipt("p1", "gatherer_witness", "g", "c1")]
        self.assertTrue(validate_receipts("p1", receipts))

    def test_replay_offline_and_deterministic(self):
        scope = ReplayScope(frozenset({"p1"}))
        self.assertEqual(verify_replay(self.cap(), scope, D, 0), [])
        self.assertTrue(verify_replay(self.cap(), scope, D, 1))
        self.assertTrue(verify_replay(self.cap(), scope, "b" * 64, 0))
        self.assertTrue(verify_replay(self.cap(), ReplayScope(frozenset({"p2"})), D, 0))


if __name__ == "__main__":
    unittest.main()
