"""Tests for the repo-queue worker shift roster reconciliation (#15341).

Oracle: issue #15341's first acceptance criterion — the registry's 22
shift jobs (2026-11-03 review) reconciled against the 33 lane
definitions in the newer repo projections, with the generation
difference explained. The expected rosters are the ones of record in
the #14222 inventory (rows 5-7) and in
doc/2026-11-26T07-50-00Z_reconciliation_repo-queue-shift-roster/.

The test parses doc/fleet-schedule-registry.md (generation 1, Surface
1) and the reconciliation record (generation 2), and asserts the
counts, the disabled pair, the complete enumeration of both rosters,
and the zero id overlap that makes the two rosters read as disjoint
in a name-based diff.

Run: python3 scripts/test_fleet_schedule_registry_roster.py
"""

import json
import os
import re
import unittest
from pathlib import Path

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = os.path.join(ROOT, "doc", "fleet-schedule-registry.md")
RECORD = os.path.join(
    ROOT,
    "doc",
    "2026-11-26T07-50-00Z_reconciliation_repo-queue-shift-roster",
    "2026-11-26T07-50-00Z_reconciliation_repo-queue-shift-roster.md",
)

PREFIX = "repo-queue-worker-shift"

CODE_PILOTS = [PREFIX] + [f"{PREFIX}-{c}" for c in "bcdefghijklmnop"]
GENERATION_1 = set(
    CODE_PILOTS
    + [
        f"{PREFIX}-nix",
        f"{PREFIX}-nix-b",
        f"{PREFIX}-openchamber",
        f"{PREFIX}-openchamber-b",
        f"{PREFIX}-opencode",
        f"{PREFIX}-opencode-b",
    ]
)
GENERATION_1_DISABLED = {f"{PREFIX}-nix-b", f"{PREFIX}-opencode-b"}

GENERATION_2 = set(
    [f"{PREFIX}-any-{c}" for c in "abcdefghijklmnopqrstuvwxy"]
    + [f"{PREFIX}-code-{c}" for c in "abcde"]
    + [f"{PREFIX}-not-code-{c}" for c in "abc"]
)


def registry_shift_rows():
    """Map each generation-1 job id in the registry to its state."""
    rows = {}
    with open(REGISTRY, encoding="utf-8") as fh:
        for line in fh:
            m = re.match(r"\| `(repo-queue-worker-shift[^`]*)`\s*\|", line)
            if m:
                state = re.search(r"\|\s*(enabled|disabled)\s*\|", line)
                rows[m.group(1)] = state.group(1) if state else None
    return rows


def record_ids():
    with open(RECORD, encoding="utf-8") as fh:
        return set(re.findall(r"`(repo-queue-worker-shift[^`]*)`", fh.read()))


class RosterReconciliationTest(unittest.TestCase):
    def test_roster_sizes(self):
        self.assertEqual(len(GENERATION_1), 22)
        self.assertEqual(len(GENERATION_2), 33)

    def test_registry_holds_exactly_generation_1(self):
        rows = registry_shift_rows()
        self.assertEqual(set(rows), GENERATION_1)

    def test_registry_disabled_pair(self):
        rows = registry_shift_rows()
        disabled = {k for k, v in rows.items() if v == "disabled"}
        enabled = {k for k, v in rows.items() if v == "enabled"}
        self.assertEqual(disabled, GENERATION_1_DISABLED)
        self.assertEqual(len(enabled), 20)

    def test_record_enumerates_both_generations(self):
        ids = record_ids()
        self.assertTrue(GENERATION_1 <= ids, GENERATION_1 - ids)
        self.assertTrue(GENERATION_2 <= ids, GENERATION_2 - ids)

    def test_generations_have_no_id_overlap(self):
        self.assertEqual(GENERATION_1 & GENERATION_2, set())


SNAPSHOT = Path(ROOT) / "doc" / "2026-12-14_1334_openchamber-schedules.json"
OPENCHAMBER_SECTION = "### 2a. OpenChamber scheduledTasks"
OPENCHAMBER_NEXT_SECTION = "### 2b. Laptop systemd user timers"
CODE_PROJECT_STORE = (
    "~/.config/openchamber/projects/path_L2hvbWUvdXNlci9naXQvY29kZQ.json"
)


def openchamber_cadence(task):
    schedule = task["schedule"]
    if schedule.get("kind") == "cron":
        return schedule["cron"]
    if schedule.get("kind") == "daily":
        return "daily@" + ",".join(f"{time}:00" for time in schedule["times"])
    raise AssertionError(f"unhandled schedule kind: {schedule}")


def openchamber_registry_rows():
    text = Path(REGISTRY).read_text(encoding="utf-8")
    section = text.split(OPENCHAMBER_SECTION, 1)[1].split(OPENCHAMBER_NEXT_SECTION, 1)[
        0
    ]
    rows = {}
    for line in section.splitlines():
        if not line.startswith("| `"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        rows[cells[0].strip("`")] = {
            "name": cells[1],
            "cadence": cells[2].strip("`").replace(" (disabled)", ""),
            "enabled": cells[3] == "True",
            "project_store": cells[4].strip("`"),
            "route": cells[5],
            "last_review": cells[9],
        }
    return rows


class OpenChamberScheduleRegistryTest(unittest.TestCase):
    """Oracle: captured live `openchamber schedule list` output, 2026-12-14."""

    @classmethod
    def setUpClass(cls):
        cls.snapshot = json.loads(SNAPSHOT.read_text(encoding="utf-8"))
        cls.tasks = {task["id"]: task for task in cls.snapshot["tasks"]}
        cls.rows = openchamber_registry_rows()

    def test_snapshot_counts_match_recorded_live_read(self):
        self.assertEqual(self.snapshot["task_count"], len(self.tasks))
        self.assertEqual(self.snapshot["task_count"], 33)
        self.assertEqual(
            self.snapshot["enabled_count"],
            sum(task["enabled"] for task in self.tasks.values()),
        )
        self.assertEqual(self.snapshot["enabled_count"], 27)

    def test_registry_has_exact_live_task_ids(self):
        self.assertEqual(set(self.rows), set(self.tasks))

    def test_registry_rows_match_live_schedule_fields(self):
        for task_id, task in self.tasks.items():
            with self.subTest(task_id=task_id):
                row = self.rows[task_id]
                self.assertEqual(row["name"], task["name"])
                self.assertEqual(row["cadence"], openchamber_cadence(task))
                self.assertEqual(row["enabled"], task["enabled"])
                self.assertEqual(row["project_store"], CODE_PROJECT_STORE)
                self.assertEqual(row["route"], f"{task['provider']} / {task['model']}")
                self.assertEqual(row["last_review"], self.snapshot["observed_at"][:10])

    def test_live_run_state_is_preserved_in_the_evidence_record(self):
        statuses = [task["last_status"] for task in self.tasks.values()]
        self.assertEqual(statuses.count("sent"), 25)
        self.assertEqual(statuses.count("error"), 2)
        self.assertEqual(statuses.count("success"), 6)
        errored = {
            task_id
            for task_id, task in self.tasks.items()
            if task["last_status"] == "error"
        }
        self.assertEqual(errored, {"oc-code-02", "oc-code-03"})
        self.assertTrue(
            all(self.tasks[task_id]["next_run_at_ms"] for task_id in errored)
        )


if __name__ == "__main__":
    unittest.main()
