import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from wasi_guest_budget_guard import world_findings, budget_findings, BASELINE_IMPORTS

WORLD = {
    "imports": sorted(BASELINE_IMPORTS),
    "storage_scope": "app-data",
    "prng_seed_source": "host-deterministic",
    "requires_baseline": True,
}
BUDGET = {
    "fuel": 10**8,
    "epoch_deadline_ticks": 100,
    "memory_bytes": 64 * 1024 * 1024,
    "table_elements": 1024,
    "instances": 4,
    "tables": 4,
}


class T(unittest.TestCase):
    def test_world_ok(self):
        self.assertEqual(world_findings(WORLD), [])

    def test_ambient_refused(self):
        self.assertTrue(
            any(
                "ambient" in f
                for f in world_findings(
                    dict(WORLD, imports=WORLD["imports"] + ["wasi:sockets/tcp@0.2.0"])
                )
            )
        )

    def test_unknown_import_refused(self):
        self.assertTrue(
            world_findings(dict(WORLD, imports=WORLD["imports"] + ["evil:thing"]))
        )

    def test_unscoped_storage_refused(self):
        self.assertTrue(world_findings(dict(WORLD, storage_scope="*")))

    def test_prng_source(self):
        self.assertTrue(world_findings(dict(WORLD, prng_seed_source="os-random")))

    def test_budget_ok(self):
        self.assertEqual(budget_findings(BUDGET), [])

    def test_unbounded_fuel_refused(self):
        self.assertTrue(budget_findings(dict(BUDGET, fuel=None)))
        self.assertTrue(budget_findings(dict(BUDGET, fuel=10**11)))

    def test_epoch_and_refill(self):
        self.assertTrue(budget_findings(dict(BUDGET, epoch_deadline_ticks=None)))
        self.assertTrue(budget_findings(dict(BUDGET, fuel_refill_on_yield=True)))


if __name__ == "__main__":
    unittest.main()
