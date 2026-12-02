#!/usr/bin/env python3
"""Guard the pm-aggregator deploy target's runtime path configuration.

Oracle: the existing systemd unit in nixos/services/pm-stack/default.nix
runs from the aggregator state directory and reads the SOPS-rendered
EnvironmentFile plus an optional OpenCode API key file. The deploy registry
must preserve those paths while keeping the file contents out of Nix.

Stdlib-only; reads the registry source in place.
"""

import os
import re
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def read(path):
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


class PmAggregatorTargetTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.services = read(os.path.join(HERE, "services.nix"))

    def target(self):
        match = re.search(r"\n  pm-aggregator = \{(.*?)\n  \};", self.services, re.S)
        self.assertIsNotNone(match, "services.nix has no pm-aggregator target")
        return match.group(1)

    def test_target_carries_runtime_paths_not_file_contents(self):
        block = self.target()
        self.assertIn('package = pmAggregator;', block)
        self.assertIn('entryPoint = "bin/pm-aggregator";', block)
        self.assertIn('workingDirectory = "/home/user/.local/state/pm-aggregator";', block)
        self.assertIn('"/home/user/.local/state/pm-aggregator/.env"', block)
        self.assertIn('"-/home/user/.local/state/opencode/mistral-api-key.env"', block)
        self.assertIn('class = "systemd";', block)
        self.assertNotIn("DATABASE_URL=", block)
        self.assertNotIn("PM_PROJECTOR_API_TOKEN=", block)


if __name__ == "__main__":
    unittest.main(verbosity=2)
