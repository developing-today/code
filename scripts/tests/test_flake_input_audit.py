import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from flake_input_audit import audit

CLEAN = """
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable"; # ?shallow=1";
    # ghost.url = "github:example/ghost";
    # ghost.inputs.nixpkgs.follows = "nowhere";
    home-manager = {
      url = "github:nix-community/home-manager";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    fleet.url = "github:dezren39/fleet";
    pinned.follows = "fleet/nixpkgs";
    disabled = {
      url = "github:example/disabled";
      inputs.mcpx-src.follows = "";
    };
    nested = {
      url = "github:example/nested";
      inputs = {
        nixpkgs.follows = "nixpkgs";
      };
    };
  };
  outputs = { self, nixpkgs, ... }: {};
}
"""


class AuditTest(unittest.TestCase):
    def test_clean_flake_passes(self):
        self.assertEqual([], audit(CLEAN))

    def test_undeclared_follows_flagged(self):
        bad = CLEAN.replace(
            'inputs.nixpkgs.follows = "nixpkgs";\n    };\n    fleet',
            'inputs.nixpkgs.follows = "nixpkgs-typo";\n    };\n    fleet',
        )
        findings = audit(bad)
        self.assertEqual(1, len(findings))
        self.assertIn("nixpkgs-typo", findings[0])

    def test_self_follow_flagged(self):
        bad = CLEAN.replace(
            'pinned.follows = "fleet/nixpkgs";', 'pinned.follows = "pinned";'
        )
        self.assertTrue(any("itself" in f for f in audit(bad)))

    def test_duplicate_url_flagged(self):
        bad = CLEAN.replace(
            'fleet.url = "github:dezren39/fleet";',
            'fleet.url = "github:nix-community/home-manager";',
        )
        self.assertTrue(any("duplicate url" in f for f in audit(bad)))

    def test_missing_inputs_block_flagged(self):
        self.assertEqual(1, len(audit("{ outputs = {}; }")))


if __name__ == "__main__":
    unittest.main()
