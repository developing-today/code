#!/usr/bin/env python3
"""Known-positive classification tests for the epic-invariant sweeper.

Oracle: code#9060 is a live invariant violation only when it is closed
with at least one open sub-issue. A closed issue with no open children
must not be reported as a live violation.

Run: python3 pm-stack/tests/test_invariant_sweeper_known_positive.py
"""

import importlib.util
import unittest
from pathlib import Path
from unittest import mock

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "invariant-sweeper.py"
spec = importlib.util.spec_from_file_location("invariant_sweeper", SCRIPT_PATH)
sweeper = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sweeper)


def github_response(*, state, total, completed, actor="developing-today[bot]"):
    return {
        "repository": {
            "issue": {
                "state": state,
                "subIssuesSummary": {"total": total, "completed": completed},
                "timelineItems": {
                    "nodes": [
                        {"actor": {"login": actor}, "createdAt": "2026-12-03T11:48:25Z"}
                    ]
                },
            }
        }
    }


class KnownPositiveStatusTests(unittest.TestCase):
    def test_closed_issue_with_no_open_children_is_not_a_live_violation(self):
        with mock.patch.object(
            sweeper,
            "gh_graphql",
            return_value=github_response(state="CLOSED", total=12, completed=12),
        ):
            result = sweeper.known_positive_status()

        self.assertEqual(result["open_sub_issues"], 0)
        self.assertEqual(result["verdict"], "not-currently-violating")
        self.assertFalse(result["detected_as_wrongful_close"])

    def test_closed_issue_with_open_children_is_a_live_violation(self):
        with mock.patch.object(
            sweeper,
            "gh_graphql",
            return_value=github_response(state="CLOSED", total=12, completed=11),
        ):
            result = sweeper.known_positive_status()

        self.assertEqual(result["open_sub_issues"], 1)
        self.assertEqual(result["verdict"], "live-violation")
        self.assertTrue(result["detected_as_wrongful_close"])


if __name__ == "__main__":
    unittest.main()
