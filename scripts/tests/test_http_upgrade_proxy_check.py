"""HTTP Upgrade proxy forwarding tests (#25875)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_upgrade_proxy_check.py"
spec = importlib.util.spec_from_file_location("http_upgrade_proxy_check", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def route(**overrides):
    base = {
        "name": "ws",
        "upstream_http_version": "1.1",
        "websocket": True,
        "proxy_http_version": "1.1",
        "forward_headers": ["Upgrade", "Connection", "Host"],
    }
    base.update(overrides)
    return base


class HttpUpgradeProxyCheckTest(unittest.TestCase):
    def test_sound_http11_websocket_route(self):
        self.assertEqual(mod.validate_route(route()), [])

    def test_missing_proxy_http_version_flagged(self):
        findings = mod.validate_route(route(proxy_http_version="1.0"))
        self.assertTrue(any("proxy_http_version" in f for f in findings))

    def test_missing_upgrade_forwarding_flagged(self):
        findings = mod.validate_route(route(forward_headers=["Connection", "Host"]))
        self.assertTrue(any("upgrade" in f for f in findings))

    def test_http2_hop_by_hop_forwarding_flagged(self):
        findings = mod.validate_route(
            route(upstream_http_version="2", extended_connect=True, alpn=["h2"])
        )
        self.assertTrue(any("connection-specific" in f for f in findings))

    def test_http2_extended_connect_sound(self):
        self.assertEqual(
            mod.validate_route(
                route(
                    upstream_http_version="2",
                    extended_connect=True,
                    alpn=["h2"],
                    forward_headers=["Host"],
                )
            ),
            [],
        )

    def test_http2_websocket_without_extended_connect_flagged(self):
        findings = mod.validate_route(
            route(upstream_http_version="2", forward_headers=["Host"])
        )
        self.assertTrue(any("Extended CONNECT" in f for f in findings))

    def test_426_must_name_protocol(self):
        findings = mod.validate_route(
            route(
                upgrade_required={"status": 426, "headers": {"Connection": "Upgrade"}}
            )
        )
        self.assertTrue(any("Upgrade header" in f for f in findings))

    def test_426_sound_on_http11(self):
        self.assertEqual(
            mod.validate_route(
                route(
                    upgrade_required={
                        "status": 426,
                        "headers": {"Upgrade": "websocket", "Connection": "Upgrade"},
                    }
                )
            ),
            [],
        )

    def test_validate_routes_aggregates(self):
        result = mod.validate_routes(
            [route(), route(name="bad", proxy_http_version="1.0")]
        )
        self.assertFalse(result["ok"])
        self.assertIn("bad", result["findings"])


if __name__ == "__main__":
    unittest.main()
