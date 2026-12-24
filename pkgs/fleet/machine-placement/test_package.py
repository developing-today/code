#!/usr/bin/env python3
"""Check the packaged machine-placement reader (#2179).

Oracle: the executable consumed by automatic queue claims must bundle the
selector and its three runtime-imported modules, and run with PyYAML available.
The machine registry remains a separate live input, not a snapshot in Nix.

Stdlib-only; reads the package derivation source.
"""

import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


class MachinePlacementPackageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = os.environ.get(
            "FLEET_MACHINE_PLACEMENT_PACKAGE",
            os.path.join(HERE, "package.nix"),
        )
        with open(path, encoding="utf-8") as fh:
            cls.package = fh.read()

    def test_reader_bundles_its_runtime_modules_and_yaml_dependency(self):
        for source in (
            "scripts/fleet-machine-placement.py",
            "scripts/validate-fleet-machine-registry.py",
            "scripts/fleet-machine-watchdog.py",
            "scripts/fleet_turso.py",
        ):
            self.assertIn(source, self.package)
        self.assertIn("python3.withPackages (ps: [ ps.pyyaml ])", self.package)
        self.assertIn('mainProgram = "fleet-machine-placement";', self.package)
        self.assertIn("/bin/fleet-machine-placement", self.package)

    def test_registry_is_not_baked_into_the_machine_reader(self):
        # Health is a watchdog-written live cache; snapshots in a store path
        # would become stale and eventually fail the two-cadence gate.
        self.assertNotIn("fleet-machine-registry.yaml", self.package)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        os.environ["FLEET_MACHINE_PLACEMENT_PACKAGE"] = sys.argv[1]
        sys.argv = sys.argv[:1]
    unittest.main(verbosity=2)
