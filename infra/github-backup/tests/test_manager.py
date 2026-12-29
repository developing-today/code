#!/usr/bin/env python3
"""Hermetic tests for the github-backup manager (#34346).

Oracle: the schedule store (infra/github-backup/schedules.json) and
the caller workflows agree, and the manager's two tools honour their
contracts — manager_apply.py rewrites ONLY the cron line between the
MANAGED SCHEDULE banners and fails loudly when the banners are
absent or ambiguous; manager_check.py judges an enabled owner green
iff a completed, successful run exists inside the window, and names
every other outcome (missing / red / workflow-not-found) distinctly.
No network, no gh: the run fetcher is the seam.

Run: python3 infra/github-backup/tests/test_manager.py
"""

import json
import os
import sys
import unittest
from datetime import datetime, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
GB = os.path.join(HERE, "..")
sys.path.insert(0, os.path.join(GB, "bin"))
import manager_apply as ma
import manager_check as mc

NOW = datetime(2026, 12, 27, 12, 0, 0, tzinfo=timezone.utc)

CALLER = """name: example
on:
  workflow_dispatch:
  schedule:
# >>> MANAGED SCHEDULE — DO NOT EDIT DIRECTLY >>>
# This cron is owned by the github-backup manager in developing-today/code


    - cron: "13 6 * * 0"


# <<< MANAGED SCHEDULE — DO NOT EDIT DIRECTLY <<<
jobs:
  archive:
    uses: dezren39/fleet/.github/workflows/github-backup-archive.yml@main
"""


def run(created_at, status="completed", conclusion="success"):
    return {"created_at": created_at, "status": status, "conclusion": conclusion}


class RewriteCron(unittest.TestCase):
    def test_replaces_only_the_banner_cron_line(self):
        out = ma.rewrite_cron(CALLER, "47 5 * * 1", "caller.yml")
        changed = [
            (a, b) for a, b in zip(CALLER.splitlines(), out.splitlines()) if a != b
        ]
        self.assertEqual(
            changed, [('    - cron: "13 6 * * 0"', '    - cron: "47 5 * * 1"')]
        )

    def test_missing_banners_fail_loudly(self):
        with self.assertRaises(ValueError):
            ma.rewrite_cron(
                'on:\n  schedule:\n    - cron: "1 1 * * *"\n', "0 0 * * *", "x.yml"
            )

    def test_no_cron_line_between_banners_fails(self):
        text = "# >>> MANAGED SCHEDULE — x\n\n# <<< MANAGED SCHEDULE — x\n"
        with self.assertRaises(ValueError):
            ma.rewrite_cron(text, "0 0 * * *", "x.yml")

    def test_two_cron_lines_between_banners_fail(self):
        text = (
            "# >>> MANAGED SCHEDULE — x\n"
            '    - cron: "1 1 * * *"\n'
            '    - cron: "2 2 * * *"\n'
            "# <<< MANAGED SCHEDULE — x\n"
        )
        with self.assertRaises(ValueError):
            ma.rewrite_cron(text, "0 0 * * *", "x.yml")

    def test_cron_outside_banners_is_untouched(self):
        text = '    - cron: "9 9 * * *"\n' + CALLER
        out = ma.rewrite_cron(text, "47 5 * * 1", "caller.yml")
        self.assertIn('    - cron: "9 9 * * *"', out.splitlines())


class ValidateCron(unittest.TestCase):
    def test_accepts_five_fields(self):
        self.assertEqual(ma.validate_cron("13 6 * * 0"), "13 6 * * 0")
        self.assertEqual(ma.validate_cron("*/15 0-6 * * 1,3"), "*/15 0-6 * * 1,3")

    def test_rejects_malformed(self):
        for bad in ("", "1 2 3", "a b c d e", "1 2 3 4 5 6", "1 2 3 4 mon"):
            with self.assertRaises(ValueError):
                ma.validate_cron(bad)


class Judge(unittest.TestCase):
    ENTRY = {
        "owner": "developing-today",
        "home_repo": "developing-today/code",
        "workflow_file": "github-backup-archive-developing-today.yml",
        "cron": "47 5 * * 1",
        "enabled": True,
    }

    def judge_with(self, runs, error=None):
        original = mc.workflow_runs
        mc.workflow_runs = lambda home_repo, workflow_file, owner: (runs, error)
        try:
            return mc.judge(dict(self.ENTRY), 7, NOW)
        finally:
            mc.workflow_runs = original

    def test_green_on_success_in_window(self):
        result = self.judge_with([run("2026-12-26T05:47:00Z")])
        self.assertTrue(result["green"])
        self.assertEqual(result["verdict"], "green")
        self.assertEqual(result["last_conclusion"], "success")

    def test_missing_when_no_runs(self):
        result = self.judge_with([])
        self.assertFalse(result["green"])
        self.assertTrue(result["verdict"].startswith("missing"))

    def test_red_when_only_failures(self):
        result = self.judge_with([run("2026-12-26T05:47:00Z", conclusion="failure")])
        self.assertFalse(result["green"])
        self.assertTrue(result["verdict"].startswith("red"))

    def test_old_success_does_not_count(self):
        result = self.judge_with([run("2026-12-01T05:47:00Z")])
        self.assertFalse(result["green"])
        self.assertTrue(result["verdict"].startswith("missing"))

    def test_workflow_not_found_is_named(self):
        result = self.judge_with([], error="workflow not found in home repo")
        self.assertFalse(result["green"])
        self.assertIn("workflow not found", result["verdict"])


class StoreShape(unittest.TestCase):
    def setUp(self):
        with open(os.path.join(GB, "config.json"), encoding="utf-8") as handle:
            self.config = json.load(handle)
        with open(os.path.join(GB, "schedules.json"), encoding="utf-8") as handle:
            self.store = json.load(handle)

    def test_every_config_owner_seeded(self):
        seeded = {e["owner"] for e in self.store["owners"]}
        self.assertEqual(seeded, set(self.config["owners"]))
        self.assertNotIn("vertexinc", seeded)

    def test_enabled_entries_are_complete(self):
        for entry in self.store["owners"]:
            if entry["enabled"]:
                self.assertTrue(entry["home_repo"], entry["owner"])
                self.assertTrue(entry["workflow_file"], entry["owner"])
                self.assertEqual(ma.validate_cron(entry["cron"]), entry["cron"])
            else:
                self.assertIn("not yet installed", entry["notes"])

    def test_developing_today_caller_matches_store(self):
        entry = next(
            e for e in self.store["owners"] if e["owner"] == "developing-today"
        )
        caller_path = os.path.join(
            GB, "..", "..", ".github", "workflows", entry["workflow_file"]
        )
        with open(caller_path, encoding="utf-8") as handle:
            text = handle.read()
        self.assertIn("# >>> MANAGED SCHEDULE", text)
        self.assertIn("# <<< MANAGED SCHEDULE", text)
        self.assertIn(f'- cron: "{entry["cron"]}"', text)
        self.assertIn(
            "uses: dezren39/fleet/.github/workflows/github-backup-archive.yml@main",
            text,
        )
        self.assertIn("owner: developing-today", text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
