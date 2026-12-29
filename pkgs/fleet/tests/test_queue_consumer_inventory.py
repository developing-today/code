"""Contract checks for the code#22556 live queue consumer inventory.

Oracle: checked-in route constants, worker bindings and consumer wiring.
The report must preserve the configured D1 route and distinguish the
claimant's D1 reader from the queue-aware SQL helper.
"""

from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[3]
REPORT = (
    ROOT / "pkgs/fleet/book/operations/fleet-queue-consumer-inventory.md"
).read_text()


class QueueConsumerInventoryTest(unittest.TestCase):
    def test_live_lane_share_readback_is_recorded_without_claiming_attribution(self):
        # Oracle: the captured native CLI output has seven daily rows; their
        # totals reconcile to 761, but all rows are excluded because the
        # execution ledger is absent or the task is cancelled/failed.
        normalized = " ".join(REPORT.split())
        self.assertIn("## D1 lane-share live readback (2026-12-12)", normalized)
        self.assertIn(
            "fleet queue lane-share --from 2026-12-05 --through 2026-12-11", normalized
        )
        self.assertIn("761 terminal tasks", normalized)
        self.assertIn("0 OpenCode, 0 direct, 761 excluded", normalized)
        self.assertIn("673 unrecorded, 76 cancelled, and 12 failed", normalized)
        self.assertIn(
            "`monitor-digest.py` reference does not name a current file", normalized
        )

    def test_native_broker_route_matches_the_d1_gateway_constant(self):
        source = (
            ROOT / "pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs"
        ).read_text()
        route = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
        self.assertIn(route, source)
        self.assertIn(route, REPORT)
        self.assertIn("QUEUE_BROKER_TURSO_URL", REPORT)

        # Both deploy paths must select D1 even for a broker artifact
        # built before the compiled-in URL changed.
        registry = (ROOT / "pkgs/deploy/services.nix").read_text()
        broker = registry.split("  queue-broker = {", 1)[1].split("\n  };", 1)[0]
        self.assertIn(f'QUEUE_BROKER_TURSO_URL = "{route}";', broker)
        home = (ROOT / "nixos/home/fleet-runtime.nix").read_text()
        self.assertIn(f"Environment=QUEUE_BROKER_TURSO_URL={route}", home)

    def test_hosted_queue_binding_matches_the_configured_d1_database(self):
        config = (ROOT / "pkgs/fleet/hosted-worker/wrangler.toml").read_text()
        self.assertIn('binding = "QUEUE_D1"', config)
        self.assertIn('database_id = "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb"', config)
        self.assertIn("backend=d1", REPORT)
        self.assertIn("issuecomment-7634905352", REPORT)

    def test_claimant_ledger_reader_uses_d1_not_turso_exec(self):
        caller = (ROOT / "pm-stack/opencode-claimant/poll.py").read_text()
        helper = (ROOT / "pkgs/fleet/turso-exec.py").read_text()
        route = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
        self.assertIn(f'LEDGER_D1_URL = "{route}"', caller)
        self.assertIn('LEDGER_TOKEN_NAME = "turso.fleet-queue-rw-token"', caller)
        self.assertIn("/v2/pipeline", caller)
        self.assertNotIn("TURSO_EXEC", caller)
        self.assertIn(f'FLEET_QUEUE_D1_URL = "{route}"', helper)
        self.assertIn("helper routes fleet-queue to D1", REPORT)
        self.assertIn("claimant now targets", REPORT)
        self.assertIn("sentinel task ID `0`", REPORT)
        self.assertIn("not used by this reader", REPORT)

    def test_snapshot_writer_route_and_event_drain_unknown_are_explicit(self):
        fetcher = (ROOT / "pkgs/fleet/fleet-fetch.py").read_text()
        event_drain = (ROOT / "scripts/fleet/event-drain/drain_events.py").read_text()
        route = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
        self.assertIn(route, fetcher)
        self.assertIn(route, REPORT)
        self.assertIn('os.environ.get("TURSO_QUEUE_URL", "")', event_drain)
        self.assertIn("does not establish the live invocation's configured URL", REPORT)

    def test_claimant_live_probe_is_complete_and_timer_gap_is_current(self):
        self.assertIn(
            "first live read-only sentinel-ID probe through that helper returned `{}` (no rows)",
            REPORT,
        )
        self.assertIn("the full claimant timer has not been run", REPORT)
        self.assertIn("issuecomment-7649664765", REPORT)
        self.assertNotIn("check the first live claimant read", REPORT)


if __name__ == "__main__":
    unittest.main(verbosity=2)
