import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from privacy_pass_batch import validate_batch, directory_consistency


def req(b, issuer="iss", t=1):
    return {"issuer": issuer, "token_type": t, "blinded_element": b}


class T(unittest.TestCase):
    def test_ok_batch(self):
        self.assertEqual(validate_batch([req("a"), req("b")]), [])

    def test_duplicate_blinded(self):
        self.assertTrue(
            any("duplicate" in e for e in validate_batch([req("a"), req("a")]))
        )

    def test_mixed_issuer(self):
        self.assertTrue(
            any(
                "mixed issuers" in e
                for e in validate_batch([req("a"), req("b", issuer="x")])
            )
        )

    def test_oversize(self):
        self.assertTrue(
            any(
                "exceeds" in e
                for e in validate_batch([req(str(i)) for i in range(5)], max_batch=4)
            )
        )

    def test_empty(self):
        self.assertEqual(validate_batch([]), ["empty batch"])

    def test_key_change_flagged(self):
        errs = directory_consistency([{"k1": ("KEY1", 1)}, {"k1": ("KEY2", 1)}])
        self.assertTrue(any("changed" in e for e in errs))

    def test_rotation_overlap(self):
        self.assertEqual(
            directory_consistency(
                [{"k1": ("A", 1)}, {"k1": ("A", 1), "k2": ("B", 1)}, {"k2": ("B", 1)}]
            ),
            [],
        )
        self.assertTrue(
            any(
                "no overlap" in e
                for e in directory_consistency([{"k1": ("A", 1)}, {"k2": ("B", 1)}])
            )
        )


if __name__ == "__main__":
    unittest.main()
