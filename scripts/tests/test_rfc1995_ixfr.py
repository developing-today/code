"""RFC 1995 IXFR framing tests (#27445)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc1995_ixfr.py"
spec = importlib.util.spec_from_file_location("rfc1995_ixfr", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
R = mod.Record
SOA_NEW = R("example.com.", "SOA", 2026122402)
SOA_OLD = R("example.com.", "SOA", 2026122401)
A = R("www.example.com.", "A")
TXT = R("www.example.com.", "TXT")


class IxfrTest(unittest.TestCase):
    def test_axfr_fallback(self):
        self.assertEqual(mod.classify_transfer([SOA_NEW, A, TXT, SOA_NEW]),
                         "axfr")

    def test_ixfr_incremental_chunks(self):
        records = [SOA_NEW, SOA_OLD, A, SOA_NEW, TXT,
                   SOA_OLD, TXT, SOA_NEW, A, SOA_NEW]
        self.assertEqual(mod.classify_transfer(records), "ixfr")

    def test_nscount_and_tc_enforced(self):
        with self.assertRaises(ValueError):
            mod.classify_transfer([SOA_NEW, A, SOA_NEW], nscount=1)
        with self.assertRaises(ValueError):
            mod.classify_transfer([SOA_NEW, A, SOA_NEW], tc=True)

    def test_single_framing_soa_serial(self):
        with self.assertRaises(ValueError):
            mod.classify_transfer([SOA_NEW, A, SOA_OLD])
        with self.assertRaises(ValueError):
            mod.classify_transfer([A, SOA_NEW])
        with self.assertRaises(ValueError):
            mod.classify_transfer([SOA_NEW])

    def test_empty_or_unordered_chunks_rejected(self):
        with self.assertRaises(ValueError):  # empty delete chunk
            mod.classify_transfer([SOA_NEW, SOA_OLD, SOA_NEW, A, SOA_NEW])
        with self.assertRaises(ValueError):  # add before delete
            mod.classify_transfer([SOA_NEW, SOA_NEW, A, SOA_NEW])
        with self.assertRaises(ValueError):  # ends in delete chunk
            mod.classify_transfer([SOA_NEW, SOA_OLD, A, SOA_NEW])


if __name__ == "__main__":
    unittest.main()
