import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hosted_session_join_policy import (
    JoinError, admit_join, plan_resume)

WORLD = {"world_id": "w1", "host_id": "h1", "hosting": "hosted",
         "signed_stream": True}
SESSION = {"session_id": "s1", "members": ["w0"]}

class T(unittest.TestCase):
    def test_hosted_admitted_per_world_authority(self):
        v = admit_join(WORLD, SESSION)
        self.assertTrue(v["admitted"])
        self.assertEqual(v["authority"], "h1")
        self.assertEqual(v["authority_model"], "per_world")
    def test_p2p_indistinguishable(self):
        a = admit_join(WORLD, SESSION)
        b = admit_join({**WORLD, "hosting": "p2p"}, SESSION)
        self.assertEqual(a, b)
    def test_unsigned_refused_despite_attestation(self):
        v = admit_join({**WORLD, "signed_stream": False,
                        "attestation": "tpm"}, SESSION)
        self.assertFalse(v["admitted"])
        self.assertEqual(v["reason"], "unsigned_stream")
    def test_duplicate_member_refused(self):
        v = admit_join({**WORLD, "world_id": "w0"}, SESSION)
        self.assertEqual(v["reason"], "already_member")
    def test_resume_replays_missed_deltas(self):
        v = plan_resume({"world_id": "w1", "last_seen_seq": 5,
                         "resume_token": "t"},
                        {"world_id": "w1", "resume_token": "t",
                         "head_seq": 9})
        self.assertEqual(v["mode"], "replay")
        self.assertEqual((v["from_seq"], v["to_seq"]), (6, 9))
        self.assertFalse(v["rederive_authority"])
    def test_resume_bad_token_refused(self):
        v = plan_resume({"world_id": "w1", "last_seen_seq": 5,
                         "resume_token": "t"},
                        {"world_id": "w1", "resume_token": "x",
                         "head_seq": 9})
        self.assertFalse(v["resumed"])
    def test_huge_gap_takes_snapshot(self):
        v = plan_resume({"world_id": "w1", "last_seen_seq": 0,
                         "resume_token": "t"},
                        {"world_id": "w1", "resume_token": "t",
                         "head_seq": 10_000_000})
        self.assertEqual(v["mode"], "snapshot")
    def test_bad_hosting_raises(self):
        with self.assertRaises(JoinError):
            admit_join({**WORLD, "hosting": "cloud"}, SESSION)

if __name__ == "__main__":
    unittest.main()
