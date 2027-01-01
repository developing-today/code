"""Guard the standalone stdenv consumer contract in flake.nix (#35759)."""

from pathlib import Path
import re
import unittest


class SharedCargoArtifacts(unittest.TestCase):
    def test_unpack_tools_follow_hook(self):
        # Oracle: pinned Crane's inheritCargoArtifactsHook.sh invokes zstd | tar.
        flake = (Path(__file__).resolve().parents[1] / "flake.nix").read_text()
        source = re.sub(r"(?m)^\s*#.*$", "", flake)
        group = re.search(
            r"optionals useSharedCargoArtifacts\s*\[([^]]*)\]", source
        )
        self.assertIsNotNone(group)
        for tool in (
            "craneLib.inheritCargoArtifactsHook",
            "(pkgs.lib.getBin pkgs.zstd)",
            "pkgs.gnutar",
        ):
            self.assertIn(tool, group[1])
        self.assertRegex(
            source,
            r"optionalAttrs useSharedCargoArtifacts\s*\{\s*cargoArtifacts = checkCargoArtifacts;",
        )


if __name__ == "__main__":
    unittest.main()
