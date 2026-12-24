import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from farm_versioned_read import VersionedSlot, HopscotchTable, expected_probes


class T(unittest.TestCase):
    def test_stable_read(self):
        s = VersionedSlot()
        s.write(b"v1")
        self.assertEqual(s.read(), b"v1")
        self.assertEqual(s.version, 2)

    def test_odd_version_torn(self):
        s = VersionedSlot(version=3, payload=b"x")
        self.assertIsNone(s.read())

    def test_hopscotch_insert_lookup(self):
        t = HopscotchTable(64, 4)
        t.insert("a", 1)
        v, p = t.lookup("a")
        self.assertEqual(v, 1)
        self.assertGreaterEqual(p, 1)

    def test_missing(self):
        t = HopscotchTable(16, 4)
        self.assertEqual(t.lookup("zz")[0], None)

    def test_neighbourhood_full(self):
        t = HopscotchTable(8, 1)
        # force collisions via same home by monkeypatching hash is hard; fill all
        for i in range(8):
            try:
                t.insert(f"k{i}", i)
            except OverflowError:
                break
        else:
            self.fail("expected overflow at neighbourhood=1")

    def test_probes_tradeoff(self):
        self.assertLess(expected_probes(0.5, 2), expected_probes(0.5, 8))
        with self.assertRaises(ValueError):
            expected_probes(1.0, 4)


if __name__ == "__main__":
    unittest.main()
