#!/usr/bin/env python3
"""Keep Renovate out of the four passive plain-mirror repositories.

Oracle: the source-repo inventory in ``plain_mirror.py`` determines the
four destination repository names; Renovate's mirror-only package rule
must match exactly those names and leave the source repositories enabled.
"""

import ast
import json
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
CONFIG = ROOT / "renovate.json"
PLAIN_MIRROR = ROOT / "infra/github-backup/bin/plain_mirror.py"


def mirror_repositories():
    tree = ast.parse(PLAIN_MIRROR.read_text())
    assignment = next(
        node
        for node in tree.body
        if isinstance(node, ast.Assign)
        and any(
            isinstance(target, ast.Name) and target.id == "FLEET_REPOS"
            for target in node.targets
        )
    )
    source_repositories = ast.literal_eval(assignment.value)
    return {
        f"developing-today/{source.split('/')[-1]}-mirror"
        for source in source_repositories
    }


class RenovateMirrorExclusionTests(unittest.TestCase):
    def test_only_the_plain_mirror_repositories_are_excluded(self):
        config = json.loads(CONFIG.read_text())
        rules = config.get("packageRules", [])
        exclusions = [rule for rule in rules if "matchRepositories" in rule]

        self.assertEqual(
            len(exclusions), 1, "one mirror-scoped exclusion rule is required"
        )
        rule = exclusions[0]
        self.assertEqual(set(rule["matchRepositories"]), mirror_repositories())
        self.assertIs(rule.get("enabled"), False)
        self.assertIsNot(config.get("enabled", True), False)


if __name__ == "__main__":
    unittest.main()
