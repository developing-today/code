import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from pm_public_url_guard import *


class T(unittest.TestCase):
    def test_workers_health_only(self):
        self.assertTrue(decide(host=WORKERS_HOST, path="/health")[0])

    def test_workers_api_denied_pre_tenant(self):
        ok, why = decide(host=WORKERS_HOST, path="/api/x")
        self.assertFalse(ok)
        self.assertIn("pre-tenant", why)

    def test_public_owner_allowed(self):
        self.assertTrue(
            decide(
                host=PUBLIC_HOST, path="/today", access_identity="drew", owner="drew"
            )[0]
        )

    def test_public_anon_denied(self):
        self.assertFalse(decide(host=PUBLIC_HOST, path="/today")[0])

    def test_public_nonowner_denied(self):
        self.assertFalse(
            decide(
                host=PUBLIC_HOST, path="/today", access_identity="eve", owner="drew"
            )[0]
        )

    def test_break_glass_tailnet(self):
        self.assertTrue(decide(host="aggregator.local", path="/", via_tailnet=True)[0])

    def test_aggregator_not_public(self):
        self.assertFalse(decide(host="aggregator.example", path="/")[0])


if __name__ == "__main__":
    unittest.main()
