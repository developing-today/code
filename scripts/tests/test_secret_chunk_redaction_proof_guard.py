import copy, sys, unittest

sys.path.insert(0, "scripts")
from secret_chunk_redaction_proof_guard import check_chunks, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_chunks(_good()), [])

    def test_unclassified(self):
        r = copy.deepcopy(_good())
        r["chunks"][0]["classification"] = None
        self.assertTrue(check_chunks(r))

    def test_unredacted(self):
        r = copy.deepcopy(_good())
        r["chunks"][1]["redacted"] = False
        self.assertTrue(check_chunks(r))

    def test_noproof(self):
        r = copy.deepcopy(_good())
        r["chunks"][1]["redaction_proof_hash"] = None
        self.assertTrue(check_chunks(r))

    def test_unnamedcopy(self):
        r = copy.deepcopy(_good())
        r["chunks"][1]["copies"][0]["named_in_remediation"] = False
        self.assertTrue(check_chunks(r))

    def test_noreceipt(self):
        r = copy.deepcopy(_good())
        r["remediation_receipt"] = None
        self.assertTrue(check_chunks(r))

    def test_badclass(self):
        r = copy.deepcopy(_good())
        r["chunks"][0]["classification"] = "weird"
        self.assertTrue(check_chunks(r))

    def test_secondcopy(self):
        r = copy.deepcopy(_good())
        r["chunks"][1]["copies"].append({"location": "replica"})
        self.assertTrue(check_chunks(r))


if __name__ == "__main__":
    unittest.main()
