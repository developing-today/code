import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import roc_cap_module_gen as gen

ENTRIES = [
    {
        "name": "net.connect",
        "purity": "L5",
        "optional": True,
        "refusal": "queue offline",
    },
    {"name": "clock.now", "purity": "L2"},
]


class RocCapGenTest(unittest.TestCase):
    def test_closed_unions_sorted(self):
        text = gen.generate(ENTRIES)
        self.assertIn("CapReq : [", text)
        self.assertLess(text.index("ClockNow"), text.index("NetConnect"))

    def test_optional_gets_refused_variant(self):
        self.assertIn("NetConnectRefused", gen.generate(ENTRIES))
        self.assertNotIn("ClockNowRefused", gen.generate(ENTRIES))

    def test_optional_without_refusal_refused(self):
        with self.assertRaises(ValueError):
            gen.generate([{"name": "net.connect", "purity": "L5", "optional": True}])

    def test_duplicate_refused(self):
        with self.assertRaises(ValueError):
            gen.generate(ENTRIES + [ENTRIES[1]])

    def test_invalid_name_and_purity_refused(self):
        with self.assertRaises(ValueError):
            gen.generate([{"name": "Net.Connect", "purity": "L1"}])
        with self.assertRaises(ValueError):
            gen.generate([{"name": "clock.now", "purity": "L9"}])

    def test_empty_registry_refused(self):
        with self.assertRaises(ValueError):
            gen.generate([])

    def test_purity_annotated(self):
        self.assertIn("purity=L5", gen.generate(ENTRIES))


if __name__ == "__main__":
    unittest.main()
