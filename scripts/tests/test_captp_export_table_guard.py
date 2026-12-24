import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from captp_export_table_guard import (
    ExportTable,
    cycle_findings,
    syrup_placement_findings,
)


class T(unittest.TestCase):
    def test_export_and_len(self):
        t = ExportTable(ceiling=2, lease_seconds=60)
        self.assertEqual(t.export("a", 0), [])
        self.assertEqual(len(t), 1)

    def test_ceiling_refused(self):
        t = ExportTable(ceiling=1, lease_seconds=60)
        t.export("a", 0)
        self.assertTrue(any("ceiling" in f for f in t.export("b", 0)))

    def test_lease_expiry_sweep(self):
        t = ExportTable(ceiling=4, lease_seconds=60)
        t.export("a", 0)
        self.assertEqual(t.sweep(61), ["a"])
        self.assertEqual(len(t), 0)

    def test_renew_extends(self):
        t = ExportTable(ceiling=4, lease_seconds=60)
        t.export("a", 0)
        self.assertEqual(t.renew("a", 50), [])
        self.assertEqual(t.sweep(100), [])

    def test_renew_expired_refused(self):
        t = ExportTable(ceiling=4, lease_seconds=60)
        t.export("a", 0)
        self.assertTrue(t.renew("a", 61))

    def test_gc_exports(self):
        t = ExportTable(ceiling=4, lease_seconds=60)
        t.export("a", 0)
        self.assertEqual(t.gc_exports(["a"]), [])
        self.assertTrue(t.gc_exports(["zzz"]))

    def test_cycles(self):
        self.assertTrue(cycle_findings({"x": ["y"], "y": ["x"]}))
        self.assertEqual(cycle_findings({"x": ["y!"], "y": ["x"]}), [])
        self.assertEqual(cycle_findings({"x": ["y"], "y": ["z"]}), [])

    def test_syrup_placement(self):
        self.assertEqual(syrup_placement_findings("ocapn-bridge", True), [])
        self.assertTrue(syrup_placement_findings("core", True))


if __name__ == "__main__":
    unittest.main()
