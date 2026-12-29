"""The platform author's wire revision comes from the same contract as host code."""

import json
from pathlib import Path
import re
import unittest


ID = Path(__file__).resolve().parents[3] / "pkgs" / "id"


class ShellRevisionTests(unittest.TestCase):
    def test_current_shell_contract_matches_wire_artifact(self):
        contract = json.loads((ID / "contract/shell-contract.v1.json").read_text())
        chapter = (ID / "book/concepts/shells.md").read_text()
        self.assertIn(
            f"contract name `{contract['contract']}`, "
            f"version {contract['version']}, revision {contract['revision']}",
            chapter,
        )

    def test_current_revision_claims_in_maintained_guides(self):
        contract = json.loads((ID / "contract/shell-contract.v1.json").read_text())
        for section in ("concepts", "development", "getting-started"):
            for path in (ID / "book" / section).glob("*.md"):
                for paragraph in path.read_text().split("\n\n"):
                    if "shell-contract.v1.json" in paragraph:
                        for version, revision in re.findall(
                            r"version (\d+), revision (\d+)", paragraph
                        ):
                            with self.subTest(path=path):
                                self.assertEqual(
                                    (int(version), int(revision)),
                                    (contract["version"], contract["revision"]),
                                )
