import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from outbox_relay_lease_fence_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_empty(self):
        self.assertTrue(validate({}))

    def test_dup_key(self):
        self.bad(lambda r: r["entries"][1].update(dedupe_key="a1"))

    def test_fence_regress(self):
        self.bad(lambda r: r["entries"][1].update(fence=2))

    def test_expired_relay(self):
        self.bad(lambda r: r["entries"][0].update(lease_expired=True, relayed=True))

    def test_gap(self):
        self.bad(lambda r: r["entries"][1].update(seq=5))

    def test_supersede(self):
        self.bad(lambda r: r["entries"][0].update(version=1))

    def test_ack(self):
        self.bad(lambda r: r["entries"][1].update(delivered=False, acked=True))

    def test_retries(self):
        self.bad(lambda r: r["entries"][0].update(retries=99))


if __name__ == "__main__":
    unittest.main()
