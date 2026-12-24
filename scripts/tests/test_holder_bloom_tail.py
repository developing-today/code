import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from holder_bloom_tail import BloomTail, bloom_params, choose_tail, main


class T(unittest.TestCase):
    def test_params(self):
        m, k = bloom_params(1000, 0.01)
        self.assertGreater(m, 9000)
        self.assertGreaterEqual(k, 1)

    def test_no_false_negatives(self):
        items = [f"held-{i}".encode() for i in range(500)]
        tail = BloomTail.build(items)
        self.assertTrue(all(item in tail for item in items))

    def test_false_positive_rate_bounded(self):
        items = [f"held-{i}".encode() for i in range(1000)]
        tail = BloomTail.build(items, 0.01)
        fp = sum(f"other-{i}".encode() in tail for i in range(2000))
        self.assertLess(fp, 100)  # ~1% expected, generous bound

    def test_small_stays_exact(self):
        self.assertEqual(choose_tail(100)["kind"], "exact")

    def test_large_uses_bloom(self):
        choice = choose_tail(10000)
        self.assertEqual(choice["kind"], "bloom")
        self.assertLess(choice["bloom_bytes"], choice["exact_bytes"])

    def test_deterministic(self):
        a = BloomTail.build([b"a", b"b"])
        b = BloomTail.build([b"b", b"a"])
        self.assertEqual(bytes(a.bits), bytes(b.bits))

    def test_validation_and_main(self):
        with self.assertRaises(ValueError):
            bloom_params(0)
        with self.assertRaises(ValueError):
            choose_tail(-1)
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
