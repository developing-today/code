import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cloud_storage_preflight_guard import CloudRun, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([CloudRun("d1")]), [])

    def test_no_creds(self):
        self.assertTrue(validate([CloudRun("d1", credentials_approved=False)]))

    def test_no_cap(self):
        self.assertTrue(validate([CloudRun("d1", spend_cap_usd=None)]))

    def test_zero_cap(self):
        self.assertTrue(validate([CloudRun("d1", spend_cap_usd=0)]))

    def test_no_region(self):
        self.assertTrue(validate([CloudRun("d1", region=None)]))

    def test_no_digest(self):
        self.assertTrue(validate([CloudRun("d1", corpus_digest=None)]))

    def test_fixture_calls(self):
        self.assertTrue(validate([CloudRun("d1", fixture_only=True, cloud_calls=2)]))

    def test_recall(self):
        self.assertTrue(validate([CloudRun("d1", recall_evaluated=True)]))


if __name__ == "__main__":
    unittest.main()
