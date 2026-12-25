import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from stream_upload_bounds import *


class T(unittest.TestCase):
    def test_verified_cap(self):
        self.assertTrue(admit_upload(512 * 1024**2, 8 * 1024**2, 0).ok)
        self.assertFalse(admit_upload(10_560 * 1024**2, 256 * 1024, 0).ok)

    def test_pending(self):
        self.assertFalse(admit_upload(GIB, 16 * 1024**2, 4 * GIB).ok)

    def test_single(self):
        self.assertFalse(admit_upload(3 * GIB, 64 * 1024**2, 0, verified=False).ok)

    def test_pages(self):
        self.assertEqual(
            list(cursor_pages(1200, 9999)), [(0, 512), (512, 1024), (1024, 1200)]
        )

    def test_memory_independent(self):
        self.assertEqual(memory_bound_bytes(1024), 512 * 128 + 4 * 1024)
        with self.assertRaises(ValueError):
            memory_bound_bytes(1, concurrency=99)

    def test_reservations(self):
        r = ReservationLedger(capacity=100)
        self.assertTrue(r.reserve("a", 60))
        self.assertFalse(r.reserve("a", 1))
        self.assertFalse(r.reserve("b", 41))
        self.assertEqual(r.release("a"), 60)
        self.assertTrue(r.reserve("b", 41))

    def test_missing(self):
        self.assertEqual(missing_parts(5, {0, 2, 4}), [1, 3])
        with self.assertRaises(ValueError):
            missing_parts(3, {3})


if __name__ == "__main__":
    unittest.main()
