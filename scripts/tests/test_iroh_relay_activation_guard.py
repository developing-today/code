import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from iroh_relay_activation_guard import (
    Activation,
    Endpoint,
    activated,
    validate_activation,
)


def act(**kw):
    base = dict(
        endpoints=(
            Endpoint("relay", "relay.fleet.internal", reachable=True),
            Endpoint("discovery", "dns.fleet.internal", reachable=True),
        ),
        fleet_zones=("fleet.internal",),
        pilot_defaults_to_self_hosted=True,
        node_ids_registry_bound=True,
        decommission_revokes_node_id=True,
    )
    base.update(kw)
    return Activation(**base)


class T(unittest.TestCase):
    def test_activated(self):
        self.assertEqual(validate_activation(act()), [])
        self.assertTrue(activated(act())[0])

    def test_placeholder_origin_refused(self):
        bad = act(
            endpoints=(
                Endpoint("relay", "relay.example.com", reachable=True),
                Endpoint("discovery", "dns.fleet.internal", reachable=True),
            )
        )
        self.assertTrue(any("placeholder" in f for f in validate_activation(bad)))
        self.assertFalse(activated(bad)[0])

    def test_foreign_zone_refused(self):
        bad = act(
            endpoints=(
                Endpoint("relay", "relay.other.net", reachable=True),
                Endpoint("discovery", "dns.fleet.internal", reachable=True),
            )
        )
        self.assertTrue(any("fleet zone" in f for f in validate_activation(bad)))

    def test_loopback_not_activated(self):
        bad = act(
            endpoints=(
                Endpoint(
                    "relay", "relay.fleet.internal", loopback_only=True, reachable=True
                ),
                Endpoint("discovery", "dns.fleet.internal", reachable=True),
            )
        )
        self.assertTrue(any("loopback" in f for f in validate_activation(bad)))

    def test_missing_discovery_named(self):
        bad = act(
            endpoints=(Endpoint("relay", "relay.fleet.internal", reachable=True),)
        )
        self.assertTrue(any("discovery" in f for f in validate_activation(bad)))

    def test_unreachable_named(self):
        bad = act(
            endpoints=(
                Endpoint("relay", "relay.fleet.internal"),
                Endpoint("discovery", "dns.fleet.internal", reachable=True),
            )
        )
        self.assertTrue(any("reachable" in f for f in validate_activation(bad)))

    def test_pilot_and_registry_requirements(self):
        self.assertTrue(validate_activation(act(pilot_defaults_to_self_hosted=False)))
        self.assertTrue(validate_activation(act(node_ids_registry_bound=False)))

    def test_decommission_revocation_required(self):
        findings = validate_activation(act(decommission_revokes_node_id=False))
        self.assertTrue(any("revoke" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
