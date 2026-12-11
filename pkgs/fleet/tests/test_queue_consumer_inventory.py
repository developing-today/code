"""Contract checks for the code#22556 live queue consumer inventory.

Oracle: checked-in route constants, worker bindings and consumer wiring.
The report must preserve the configured D1 route and keep the stale direct
Turso claimant path visible until that consumer is migrated.
"""

from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[3]
REPORT = (ROOT / "pkgs/fleet/book/operations/fleet-queue-consumer-inventory.md").read_text()


class QueueConsumerInventoryTest(unittest.TestCase):
    def test_native_broker_route_matches_the_d1_gateway_constant(self):
        source = (ROOT / "pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs").read_text()
        route = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
        self.assertIn(route, source)
        self.assertIn(route, REPORT)
        self.assertIn("QUEUE_BROKER_TURSO_URL", REPORT)

    def test_hosted_queue_binding_matches_the_configured_d1_database(self):
        config = (ROOT / "pkgs/fleet/hosted-worker/wrangler.toml").read_text()
        self.assertIn('binding = "QUEUE_D1"', config)
        self.assertIn('database_id = "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb"', config)
        self.assertIn("backend=d1", REPORT)
        self.assertIn("issuecomment-7634905352", REPORT)

    def test_claimant_direct_turso_read_remains_a_named_cutover_gap(self):
        caller = (ROOT / "pm-stack/opencode-claimant/poll.py").read_text()
        helper = (ROOT / "pkgs/fleet/turso-exec.py").read_text()
        self.assertIn('TURSO_EXEC = HOME_DIR / "tools" / "turso-exec.py"', caller)
        self.assertIn('LEDGER_DB = "fleet-queue"', caller)
        self.assertIn("https://api.turso.tech/v1/organizations/", helper)
        self.assertIn(".aws-us-east-1.turso.io/v2/pipeline", helper)
        self.assertIn("Still reaches the old Turso service", REPORT)
        self.assertIn("remaining consumer to migrate", REPORT)

    def test_snapshot_writer_route_and_event_drain_unknown_are_explicit(self):
        fetcher = (ROOT / "pkgs/fleet/fleet-fetch.py").read_text()
        event_drain = (ROOT / "scripts/fleet/event-drain/drain_events.py").read_text()
        route = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
        self.assertIn(route, fetcher)
        self.assertIn(route, REPORT)
        self.assertIn('os.environ.get("TURSO_QUEUE_URL", "")', event_drain)
        self.assertIn("does not establish the live invocation's configured URL", REPORT)


if __name__ == "__main__":
    unittest.main(verbosity=2)
