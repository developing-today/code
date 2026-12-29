"""DNS NOTIFY topology tests (#27416)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "dns_notify_topology.py"
spec = importlib.util.spec_from_file_location("dns_notify_topology", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
S = mod.Server


class DnsNotifyTopologyTest(unittest.TestCase):
    def test_sound_topology_passes(self):
        servers = [
            S("ns1.example", ("192.0.2.1",), also_notify=("stealth.example",)),
            S("ns2.example", primaries=("ns1.example",)),
            S("stealth.example", primaries=("ns1.example",), stealth=True),
        ]
        self.assertEqual(mod.validate_zone(servers), [])

    def test_stealth_without_also_notify_flagged(self):
        servers = [
            S("ns1.example"),
            S("stealth.example", primaries=("ns1.example",), stealth=True),
        ]
        findings = mod.validate_zone(servers)
        self.assertTrue(any("stealth" in f and "also-notify" in f for f in findings))

    def test_stealth_notified_by_address_passes(self):
        servers = [
            S("ns1.example", also_notify=("192.0.2.3",)),
            S(
                "stealth.example",
                ("192.0.2.3",),
                primaries=("ns1.example",),
                stealth=True,
            ),
        ]
        self.assertEqual(mod.validate_zone(servers), [])

    def test_stealth_notified_by_non_primary_still_flagged(self):
        servers = [
            S("ns1.example"),
            S(
                "ns2.example",
                primaries=("ns1.example",),
                also_notify=("stealth.example",),
            ),
            S("stealth.example", primaries=("ns1.example",), stealth=True),
        ]
        self.assertTrue(any("stealth" in f for f in mod.validate_zone(servers)))

    def test_transfer_cycle_flagged(self):
        servers = [
            S("a.example", primaries=("c.example",)),
            S("b.example", primaries=("a.example",)),
            S("c.example", primaries=("b.example",)),
        ]
        findings = mod.validate_zone(servers)
        self.assertTrue(any("cycle" in f for f in findings))

    def test_multi_tier_acyclic_passes(self):
        servers = [
            S("ns1.example"),
            S("mid.example", primaries=("ns1.example",)),
            S("leaf.example", primaries=("mid.example",)),
        ]
        self.assertEqual(mod.validate_zone(servers), [])
        self.assertIsNone(mod.find_transfer_cycle(servers))

    def test_unknown_also_notify_and_self_notify_flagged(self):
        servers = [S("ns1.example", also_notify=("ghost.example", "ns1.example"))]
        findings = mod.validate_zone(servers)
        self.assertTrue(any("not a known server" in f for f in findings))
        self.assertTrue(any("itself" in f for f in findings))

    def test_notify_disabled_with_dependents_flagged(self):
        servers = [
            S("ns1.example", notify=False),
            S("ns2.example", primaries=("ns1.example",)),
        ]
        self.assertTrue(
            any("notify is disabled" in f for f in mod.validate_zone(servers))
        )


if __name__ == "__main__":
    unittest.main()
