import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import quota_cap as qc  # noqa: E402

ROOT = qc.root_cap("hub", (100, 100, 100, 10, 50, 20), 2000)


class QuotaCapTest(unittest.TestCase):
    def test_attenuation_shrinks_and_names_parent(self):
        child = qc.attenuate(ROOT, "world:a", (50, 100, 10, 10, 50, 5), 1500)
        self.assertEqual(child.parent, "hub")
        self.assertTrue(qc.is_live(child, 1499))
        self.assertFalse(qc.is_live(child, 1500))

    def test_widening_any_vector_refused(self):
        with self.assertRaises(qc.QuotaCapError):
            qc.attenuate(ROOT, "world:a", (50, 101, 10, 10, 50, 5), 1500)

    def test_child_lease_outliving_parent_refused(self):
        with self.assertRaises(qc.QuotaCapError):
            qc.attenuate(ROOT, "world:a", (50, 50, 10, 10, 50, 5), 2001)

    def test_malformed_limits_refused(self):
        for bad in (
            (1, 2, 3),
            (100, -1, 100, 10, 50, 20),
            (100, True, 100, 10, 50, 20),
        ):
            with self.assertRaises(qc.QuotaCapError):
                qc.root_cap("hub", bad, 2000)

    def test_usage_within_cap_and_lease(self):
        self.assertTrue(qc.check_usage(ROOT, (100, 0, 0, 0, 0, 0), 1000))
        with self.assertRaises(qc.QuotaCapError):
            qc.check_usage(ROOT, (101, 0, 0, 0, 0, 0), 1000)
        with self.assertRaises(qc.QuotaCapError):
            qc.check_usage(ROOT, (1, 0, 0, 0, 0, 0), 2000)

    def test_dominant_share_is_max_fraction(self):
        self.assertEqual(
            qc.dominant_share((50, 10, 0, 5, 0, 0), (100, 100, 100, 10, 50, 20)), 0.5
        )
        with self.assertRaises(qc.QuotaCapError):
            qc.dominant_share((1, 0, 0, 0, 0, 0), (0, 100, 100, 10, 50, 20))

    def test_verify_chain_hops(self):
        child = qc.attenuate(ROOT, "world:a", (50, 50, 50, 5, 25, 10), 1500)
        leaf = qc.attenuate(child, "app:b", (10, 10, 10, 1, 5, 2), 1000)
        self.assertIs(qc.verify_chain([ROOT, child, leaf]), leaf)
        forged = qc.QuotaCap("app:b", (10, 10, 10, 1, 5, 2), 1000, "hub")
        with self.assertRaises(qc.QuotaCapError):
            qc.verify_chain([ROOT, child, forged])


if __name__ == "__main__":
    unittest.main()
