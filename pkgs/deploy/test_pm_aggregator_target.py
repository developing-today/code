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
        cls.pm_stack = read(
            os.path.join(HERE, "../../nixos/services/pm-stack/default.nix")
        )
        cls.deploy_package = read(os.path.join(HERE, "default.nix"))
        cls.hosts = read(os.path.join(HERE, "../../nixos/hosts/default.nix"))

    def target(self):
        match = re.search(r"\n  pm-aggregator = \{(.*?)\n  \};", self.services, re.S)
        self.assertIsNotNone(match, "services.nix has no pm-aggregator target")
        return match.group(1)

    def test_target_carries_runtime_paths_not_file_contents(self):
        block = self.target()
        self.assertIn("package = pmAggregator;", block)
        self.assertIn('entryPoint = "bin/pm-aggregator";', block)
        self.assertIn(
            'workingDirectory = "/home/user/.local/state/pm-aggregator";', block
        )
        self.assertIn('"/home/user/.local/state/pm-aggregator/.env"', block)
        self.assertIn('"-/home/user/.local/state/opencode/mistral-api-key.env"', block)
        self.assertIn('class = "systemd";', block)
        self.assertNotIn("DATABASE_URL=", block)
        self.assertNotIn("PM_PROJECTOR_API_TOKEN=", block)

    def test_target_preserves_active_prestart_and_signal_witness(self):
        # Oracle: nixos/services/pm-stack/default.nix runs a best-effort
        # credential refresh before start, then puts pm-aggregator under
        # sigterm-witness so stop signals are logged before forwarding.
        block = self.target()
        self.assertIn(
            'ExecStartPre = "-${home}/.local/bin/fleet-feed-oc-password.sh";',
            self.pm_stack,
        )
        self.assertRegex(self.pm_stack, r"\$\{sigtermWitness\}/bin/sigterm-witness")
        self.assertRegex(
            block,
            r'execStartPre\s*=\s*\[\s*\{[^}]*argv\s*=\s*\[\s*"/home/user/\.local/bin/fleet-feed-oc-password\.sh"\s*\];[^}]*ignoreFailure\s*=\s*true;',
        )
        self.assertIn("execStartPrefix = [", block)
        self.assertIn('"${sigtermWitness}/bin/sigterm-witness"', block)
        self.assertIn(
            '"/home/user/.local/state/pm-aggregator/sigterm-witness.log"', block
        )
        self.assertIn(
            "sigtermWitness = callPackage ../../pkgs/sigterm-witness/package.nix { };",
            self.deploy_package,
        )
        self.assertIn(
            "inherit bash coreutils;",
            self.deploy_package,
        )
        self.assertIn(
            'pmAggregatorBackendReady = writeText "pm-aggregator-backend-ready.sh"',
            self.deploy_package,
        )
        self.assertIn('"${coreutils}/bin/env"', block)
        self.assertIn('"PM_AGG_HOSTS=127.0.0.1"', block)
        self.assertIn('"PM_AGG_PORT=14870"', block)
        self.assertIn('"PM_AGG_FRESHNESS_PORT=14871"', block)
        self.assertIn(
            'ExecStart =\n              "${sigtermWitness}/bin/sigterm-witness --log ${aggState}/sigterm-witness.log "',
            self.pm_stack,
        )
        self.assertIn(
            '"${pkgs.coreutils}/bin/env PM_AGG_HOSTS=127.0.0.1 '
            "PM_AGG_PORT=${toString cfg.aggregatorBackendPort} "
            'PM_AGG_FRESHNESS_PORT=${toString cfg.aggregatorFreshnessBackendPort} "',
            self.pm_stack,
        )
        self.assertIn("aggregatorSocketActivation", self.pm_stack)
        self.assertIn(
            "ExecStartPost = lib.optional cfg.aggregatorSocketActivation", self.pm_stack
        )
        self.assertIn(
            '"${pkgs.bash}/bin/bash ${./pm-aggregator-backend-ready.sh} '
            '${toString cfg.aggregatorBackendPort} 30"',
            self.pm_stack,
        )
        self.assertIn("execStartPost = [", block)
        self.assertIn('"${bash}/bin/bash"', block)
        self.assertIn('"${pmAggregatorBackendReady}"', block)
        self.assertIn('"14870"', block)
        self.assertIn('"30"', block)
        self.assertIn("aggregatorBackendPort = lib.mkOption", self.pm_stack)
        self.assertIn("default = 14870;", self.pm_stack)
        self.assertIn("default = 14871;", self.pm_stack)

    def test_amd_handoff_gate_preserves_current_owner_until_cutover(self):
        # Oracle: design PR #5764 §7 requires an explicit ownership
        # handoff. Keep the live host's Home Manager unit until the
        # generation is actually deployed in the cutover slice.
        self.assertIn("aggregatorDeployManaged = lib.mkEnableOption", self.pm_stack)
        self.assertIn(
            "pm-aggregator = lib.mkIf (!cfg.aggregatorDeployManaged)",
            self.pm_stack,
        )
        self.assertNotIn("aggregatorDeployManaged = true;", self.hosts)

    def test_deploy_environment_covers_the_active_aggregator_unit(self):
        # Oracle: every explicit Environment assignment in the active
        # systemd unit must also be present in the generated deploy target;
        # EnvironmentFile paths are checked separately above. This prevents
        # the first off-checkout launch from silently losing runtime config.
        start = self.pm_stack.index("systemd.user.services")
        unit_start = self.pm_stack.index(
            "pm-aggregator = lib.mkIf (!cfg.aggregatorDeployManaged) {", start
        )
        environment_start = self.pm_stack.index("Environment = [", unit_start)
        environment_end = self.pm_stack.index("];", environment_start)
        unit_block = self.pm_stack[environment_start:environment_end]
        unit_environment = dict(
            re.findall(r'"([A-Z][A-Z0-9_]*)=([^"\\]*)"', unit_block)
        )

        target = self.target()
        target_environment = re.search(r"environment = \{(.*?)\n    \};", target, re.S)
        self.assertIsNotNone(target_environment, "deploy target has no environment map")
        target_values = dict(
            re.findall(
                r'^\s*([A-Z][A-Z0-9_]*)\s*=\s*"([^\"]*)"',
                target_environment.group(1),
                re.M,
            )
        )

        missing = sorted(unit_environment.keys() - target_values.keys())
        self.assertFalse(
            missing, f"deploy target drops active unit environment keys: {missing}"
        )

        # Normalize the unit module's local Nix bindings and its default
        # projector port before comparing source and target values.
        replacements = {
            "${home}": "/home/user",
            "${aggState}": "/home/user/.local/state/pm-aggregator",
            "${projState}": "/home/user/.local/state/pm-projector",
            "${toString cfg.projectorPort}": "7801",
            "${toString cfg.coreProjectorPort}": "7802",
        }
        mismatched = {}
        for key, value in unit_environment.items():
            expected = value
            for source, replacement in replacements.items():
                expected = expected.replace(source, replacement)
            if target_values[key] != expected:
                mismatched[key] = {"unit": expected, "deploy": target_values[key]}
        self.assertEqual(
            mismatched, {}, f"deploy target changes active unit values: {mismatched}"
        )

    def test_embedded_projector_listener_matches_the_deploy_target(self):
        # Oracle: the embedded listener from #19852 binds a distinct
        # private loopback port and reads the same projector database as
        # the standalone service. The deploy target must carry the exact
        # listener settings while retaining the standalone fallback.
        start = self.pm_stack.index("systemd.user.services")
        unit_start = self.pm_stack.index(
            "pm-aggregator = lib.mkIf (!cfg.aggregatorDeployManaged) {", start
        )
        environment_start = self.pm_stack.index("Environment = [", unit_start)
        environment_end = self.pm_stack.index("];", environment_start)
        unit_environment = dict(
            re.findall(
                r'"([A-Z][A-Z0-9_]*)=([^"\\]*)"',
                self.pm_stack[environment_start:environment_end],
            )
        )

        target_environment = re.search(
            r"environment = \{(.*?)\n    \};", self.target(), re.S
        )
        self.assertIsNotNone(target_environment, "deploy target has no environment map")
        target_values = dict(
            re.findall(
                r'^\s*([A-Z][A-Z0-9_]*)\s*=\s*"([^\"]*)"',
                target_environment.group(1),
                re.M,
            )
        )

        unit_port = unit_environment.get("PM_CORE_PROJECTOR_PORT")
        self.assertIsNotNone(
            unit_port, "pm-aggregator unit must enable the embedded listener"
        )
        unit_port = unit_port.replace("${toString cfg.coreProjectorPort}", "7802")
        self.assertEqual(
            unit_port, "7802", "embedded listener must use its private loopback port"
        )
        self.assertEqual(target_values.get("PM_CORE_PROJECTOR_PORT"), unit_port)

        database_url = "file:/home/user/.local/state/pm-projector/projector.db"
        self.assertEqual(
            unit_environment.get("PM_CORE_PROJECTOR_DATABASE_URL"),
            "file:${projState}/projector.db",
        )
        self.assertEqual(
            target_values.get("PM_CORE_PROJECTOR_DATABASE_URL"), database_url
        )
        self.assertEqual(target_values.get("PM_PROJECTOR_URL"), "http://127.0.0.1:7801")

        # Keep the rollback deployment available in this slice.
        self.assertRegex(
            self.pm_stack,
            r"(?s)systemd\.user\.services\s*=\s*\{.*?\n\s*pm-projector\s*=\s*\{",
        )
        projector_target = re.search(
            r"\n  pm-projector = \{(.*?)\n  \};", self.services, re.S
        )
        self.assertIsNotNone(
            projector_target, "standalone projector deploy target is required"
        )
        self.assertIn('PORT = "7801";', projector_target.group(1))


if __name__ == "__main__":
    unittest.main(verbosity=2)
