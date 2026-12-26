import sys, unittest

sys.path.insert(0, "scripts")
from embed_provenance_audit import Embed, classify, audit


class T(unittest.TestCase):
    def test_ok_git(self):
        e = Embed("a", "developing-today/code@abc1234:scripts/x.py", "git")
        self.assertEqual(classify(e), "ok-git")

    def test_ok_system(self):
        e = Embed("b", "restic@amd-6@2026-11-24", "system")
        self.assertEqual(classify(e), "ok-system")

    def test_missing(self):
        self.assertEqual(classify(Embed("c", None, "git")), "missing-mark")
        self.assertEqual(classify(Embed("c", "  ", "system")), "missing-mark")

    def test_path_escape(self):
        e = Embed("d", "developing-today/code@abc1234:../secret", "git")
        self.assertEqual(classify(e), "path-escapes-repo")
        e2 = Embed("d", "developing-today/code@abc1234:/etc/passwd", "git")
        self.assertEqual(classify(e2), "path-escapes-repo")

    def test_wrong_kind_both_ways(self):
        self.assertEqual(
            classify(Embed("e", "restic@amd-6@2026-11-24", "git")), "wrong-mark-kind"
        )
        self.assertEqual(
            classify(Embed("e", "o/r@abc1234:p.py", "system")), "wrong-mark-kind"
        )

    def test_malformed_and_short_hash(self):
        self.assertEqual(classify(Embed("f", "garbage", "system")), "malformed-mark")
        self.assertEqual(classify(Embed("g", "o/r@abc:p.py", "git")), "hash-too-short")

    def test_audit_counts_and_repair_order(self):
        embeds = [
            Embed("z", "garbage", "system"),
            Embed("a", None, "git"),
            Embed("m", "o/r@abc1234:p.py", "git"),
        ]
        r = audit(embeds)
        self.assertEqual(r["total"], 3)
        self.assertEqual(r["ok"], 1)
        self.assertEqual(r["defect_ids"], ["a", "z"])
        self.assertAlmostEqual(r["ok_fraction"], 1 / 3)
        self.assertEqual(audit([])["ok_fraction"], 1.0)


if __name__ == "__main__":
    unittest.main()
