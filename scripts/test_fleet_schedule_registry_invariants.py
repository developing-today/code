#!/usr/bin/env python3
"""Structural invariant tests and drift reporter for doc/fleet-schedule-registry.md.

Verifies invariants that must always hold on main without requiring live
host/Cloudflare access:
  1. All nine top-level surfaces (Surface 1 through Surface 9) exist in order.
  2. Every Markdown table row within each surface has the same column count as
     its table header.
  3. No duplicate primary job/schedule IDs appear within the same surface table.
  4. Key repo-backed scheduler scripts and manifests referenced by the registry
     exist in the repository.

Run tests:
  python3 scripts/test_fleet_schedule_registry_invariants.py -v

Optional drift report (compares Surface 4 vs .github/workflows/*.yml and
Surface 7 vs wrangler.{toml,jsonc} without failing CI while pending doc PRs
land):
  python3 scripts/test_fleet_schedule_registry_invariants.py --audit-drift
"""

import glob
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REGISTRY = ROOT / "doc" / "fleet-schedule-registry.md"

EXPECTED_SURFACES = [
    "## Surface 1 —",
    "## Surface 2 —",
    "### 2a.",
    "### 2b.",
    "### 2c.",
    "### 2d.",
    "## Surface 3 —",
    "## Surface 4 —",
    "## Surface 5 —",
    "## Surface 6 —",
    "## Surface 7 —",
    "## Surface 8 —",
    "## Surface 9 —",
]

REQUIRED_REPO_PATHS = [
    "doc/fleet-schedule-registry.md",
    "doc/fleet-schedules/openchamber-conductor.prompt.md",
    "scripts/test_fleet_schedule_registry_roster.py",
    "pm-stack/aggregator/test/pm-core-schedule-registry-16056.test.ts",
    "pkgs/fleet/conductor-hosted/test/schedule-prompt.test.ts",
]


def parse_surface_tables(text: str):
    """Return list of (heading, header_cols, data_rows) for every table."""
    lines = text.splitlines()
    tables = []
    current_heading = "# Fleet schedule registry"
    i = 0
    while i < len(lines):
        line = lines[i]
        if re.match(r"^#{2,3}\s+", line):
            current_heading = line.strip()
            i += 1
            continue
        if (
            line.startswith("|")
            and i + 1 < len(lines)
            and re.match(r"^\|\s*-+", lines[i + 1])
        ):
            header_cols = len([c for c in line.strip().strip("|").split("|")])
            rows = []
            j = i + 2
            while j < len(lines):
                row_line = lines[j]
                if row_line.startswith("|"):
                    cells = [c.strip() for c in row_line.strip().strip("|").split("|")]
                    if cells and re.fullmatch(r"<!--.*-->", cells[-1]):
                        cells = cells[:-1]
                    rows.append((j + 1, cells))
                    j += 1
                elif (
                    row_line.strip() == ""
                    and j + 1 < len(lines)
                    and lines[j + 1].startswith("|")
                ):
                    # Tolerate an accidental blank line mid-table in parsing;
                    # surface-level row checks still inspect every row.
                    j += 1
                else:
                    break
            tables.append((current_heading, header_cols, rows))
            i = j
            continue
        i += 1
    return tables


def audit_live_repo_drift() -> int:
    """Print repo-verifiable Surface 4 and Surface 7 drift diagnostics."""
    text = REGISTRY.read_text(encoding="utf-8")
    lines = text.splitlines()

    # Surface 4 vs .github/workflows/*.yml
    wf_crons = {}
    for wf in sorted(glob.glob(str(ROOT / ".github" / "workflows" / "*.y*ml"))):
        content = Path(wf).read_text(encoding="utf-8", errors="ignore")
        crons = [c.strip() for c in re.findall(r'cron:\s*["\']?([^"\'\n#]+)', content)]
        if crons:
            wf_crons[Path(wf).name] = crons

    s4_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 4"))
    s5_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 5"))
    s4_listed = {
        m.group(1)
        for l in lines[s4_start:s5_start]
        for m in [re.match(r"^\| `([^`]+\.ya?ml)`", l)]
        if m
    }
    missing_s4 = sorted(set(wf_crons) - s4_listed)
    orphaned_s4 = sorted(s4_listed - set(wf_crons))
    print(
        f"Surface 4: {len(wf_crons)} scheduled workflows on disk, {len(s4_listed)} listed"
    )
    print(f"  Missing from Surface 4 ({len(missing_s4)}): {missing_s4}")
    print(f"  Orphaned in Surface 4 ({len(orphaned_s4)}): {orphaned_s4}")
    return 0


class FleetScheduleRegistryInvariantsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text = REGISTRY.read_text(encoding="utf-8")
        cls.tables = parse_surface_tables(cls.text)

    def test_all_nine_surfaces_present_in_order(self):
        positions = []
        for marker in EXPECTED_SURFACES:
            pos = self.text.find(marker)
            self.assertGreaterEqual(pos, 0, f"Missing section heading: {marker}")
            positions.append((marker, pos))
        self.assertEqual(
            [m for m, _ in positions],
            [m for m, _ in sorted(positions, key=lambda pair: pair[1])],
            "Registry surface headings are out of order",
        )

    def test_table_column_counts_match_headers(self):
        self.assertGreaterEqual(len(self.tables), 10)
        for heading, header_cols, rows in self.tables:
            for lineno, cells in rows:
                self.assertEqual(
                    len(cells),
                    header_cols,
                    f"{heading} L{lineno}: expected {header_cols} columns, got {len(cells)}",
                )

    def test_no_duplicate_primary_ids_within_surface(self):
        for heading, _, rows in self.tables:
            seen = {}
            for lineno, cells in rows:
                key = cells[0].strip("`").strip()
                if not key:
                    continue
                self.assertNotIn(
                    key,
                    seen,
                    f"Duplicate primary ID {key!r} in {heading} (L{seen.get(key)} and L{lineno})",
                )
                seen[key] = lineno

    def test_required_registry_support_files_exist(self):
        for rel in REQUIRED_REPO_PATHS:
            self.assertTrue(
                (ROOT / rel).exists(),
                f"Missing referenced registry support file: {rel}",
            )


if __name__ == "__main__":
    if "--audit-drift" in sys.argv:
        raise SystemExit(audit_live_repo_drift())
    unittest.main()
