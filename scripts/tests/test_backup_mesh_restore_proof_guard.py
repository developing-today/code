import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import backup_mesh_restore_proof_guard as g


class T(unittest.TestCase):
    def test_0(self):
        r = dict(g.GOOD)
        r["retention_days"] = 7
        self.assertTrue(g.validate(r), "retention_days")

    def test_1(self):
        r = dict(g.GOOD)
        r["encrypted"] = False
        self.assertTrue(g.validate(r), "encrypted")

    def test_2(self):
        r = dict(g.GOOD)
        r["legs"] = 1
        self.assertTrue(g.validate(r), "legs")

    def test_3(self):
        r = dict(g.GOOD)
        r["restore_proof_age_days"] = 90
        self.assertTrue(g.validate(r), "restore_proof_age_days")

    def test_4(self):
        r = dict(g.GOOD)
        r["restore_verified"] = False
        self.assertTrue(g.validate(r), "restore_verified")

    def test_5(self):
        r = dict(g.GOOD)
        r["snapshot_age_h"] = 100
        self.assertTrue(g.validate(r), "snapshot_age_h")

    def test_6(self):
        r = dict(g.GOOD)
        r["d1_included"] = False
        self.assertTrue(g.validate(r), "d1_included")

    def test_7(self):
        r = dict(g.GOOD)
        r["prune_without_proof"] = True
        self.assertTrue(g.validate(r), "prune_without_proof")


if __name__ == "__main__":
    unittest.main()
