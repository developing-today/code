import unittest
from dataclasses import replace
import sys, os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from world_month_cost_basis_guard import (
    WorldMonthCostBasisGuardSlice,
    validate,
    _sound as sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([sound()]), [])

    def test_missing_deployment_named(self):
        s = replace(sound(), deployment_named=False)
        self.assertTrue(
            any("deployment," in x or "deployment_named" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_provisioned_and_active(self):
        s = replace(sound(), provisioned_and_active=False)
        self.assertTrue(
            any("both" in x or "provisioned_and_active" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_idle_visible(self):
        s = replace(sound(), idle_visible=False)
        self.assertTrue(
            any("idle" in x or "idle_visible" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_categories_separated(self):
        s = replace(sound(), categories_separated=False)
        self.assertTrue(
            any(
                "compute/storage/egress/shared" in x or "categories_separated" in x
                for x in validate([s])
            )
            or validate([s])
        )

    def test_missing_sources_cited(self):
        s = replace(sound(), sources_cited=False)
        self.assertTrue(
            any("provider" in x or "sources_cited" in x for x in validate([s]))
            or validate([s])
        )

    def test_missing_estimate_not_measured(self):
        s = replace(sound(), estimate_not_measured=False)
        self.assertTrue(
            any("estimates" in x or "estimate_not_measured" in x for x in validate([s]))
            or validate([s])
        )

    def test_duplicate(self):
        self.assertTrue(any("duplicate" in x for x in validate([sound(), sound()])))


if __name__ == "__main__":
    unittest.main()
