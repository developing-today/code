import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dns_nxdomain_synthesis import Zone, can_synthesize_nxdomain

ZONE = Zone(
    "example.com",
    {
        "www.example.com": ["A", "AAAA"],
        "a.b.example.com": ["A"],
        "alias.example.com": ["CNAME"],
        "gone-alias.example.com": ["CNAME"],
    },
)
TARGETS = {
    "alias.example.com.": "www.example.com",
    "gone-alias.example.com.": "missing.example.com",
}


class NxdomainSynthesisTest(unittest.TestCase):
    def test_existing_and_nodata(self):
        ans = ZONE.answer("www.example.com", "A")
        self.assertEqual("NOERROR", ans["rcode"])
        self.assertFalse(ans["nodata"])
        ans = ZONE.answer("www.example.com", "MX")
        self.assertEqual("NOERROR", ans["rcode"])
        self.assertTrue(ans["nodata"])

    def test_empty_non_terminal_is_nodata_not_nxdomain(self):
        self.assertEqual("ent", ZONE.classify("b.example.com"))
        ans = ZONE.answer("b.example.com", "A")
        self.assertEqual("NOERROR", ans["rcode"])
        self.assertTrue(ans["nodata"])

    def test_nxdomain_and_descendants(self):
        self.assertEqual("nxdomain", ZONE.classify("nope.example.com"))
        self.assertEqual("nxdomain", ZONE.classify("x.nope.example.com"))
        self.assertEqual("nxdomain", ZONE.classify("x.b.example.com"))
        ans = ZONE.answer("nope.example.com", "A")
        self.assertEqual("NXDOMAIN", ans["rcode"])
        self.assertEqual("nope.example.com.", ans["nxdomain_name"])

    def test_rfc8020_synthesis_scope(self):
        self.assertTrue(
            can_synthesize_nxdomain("nope.example.com", "deep.nope.example.com")
        )
        self.assertFalse(
            can_synthesize_nxdomain("nope.example.com", "nope.example.com")
        )
        self.assertFalse(
            can_synthesize_nxdomain("nope.example.com", "other.example.com")
        )
        self.assertFalse(can_synthesize_nxdomain("nope.example.com", "example.com"))

    def test_cname_to_existing_and_to_nxdomain(self):
        ans = ZONE.answer("alias.example.com", "A", TARGETS)
        self.assertEqual("NOERROR", ans["rcode"])
        self.assertEqual(["alias.example.com."], ans["cname_chain"])
        ans = ZONE.answer("gone-alias.example.com", "A", TARGETS)
        self.assertEqual("NXDOMAIN", ans["rcode"])
        # NXDOMAIN scope is the target, not the CNAME owner.
        self.assertEqual("missing.example.com.", ans["nxdomain_name"])
        self.assertEqual("exists", ZONE.classify("gone-alias.example.com"))

    def test_outside_zone_rejected(self):
        with self.assertRaises(ValueError):
            ZONE.classify("www.other.example")


if __name__ == "__main__":
    unittest.main()
