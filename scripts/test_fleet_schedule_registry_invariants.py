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
Surface 7 vs wrangler*.{toml,jsonc} without failing CI while pending doc PRs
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


def extract_active_workflow_crons(content: str) -> list[str]:
    """Return non-commented cron expressions from a GitHub Actions workflow."""
    crons = []
    for line in content.splitlines():
        if line.lstrip().startswith("#"):
            continue
        m = re.search(r'cron:\s*["\']?([^"\'\n#]+)', line)
        if m:
            crons.append(m.group(1).strip())
    return crons


def parse_surface4_workflows(
    lines: list[str],
    repo_scope: str = "developing-today/code",
) -> dict[str, tuple[int, str]]:
    """Map workflow basename -> (1-based line, cadence cell) in Surface 4.

    Handles both ``| `foo.yml` |`` and ``| `foo` (`.github/workflows/foo.yml`) |``
    row formats, scoped to ``repo_scope`` so external-repo rows (for example
    ``dezren39/darwin-nix``) do not collide with local workflow filenames.
    """
    s4_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 4"))
    s5_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 5"))
    found: dict[str, tuple[int, str]] = {}
    for idx in range(s4_start, s5_start):
        line = lines[idx]
        if not line.startswith("|") or re.match(r"^\|\s*-+", line):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 3 or cells[1] != repo_scope:
            continue
        m = re.search(r"([A-Za-z0-9_.-]+\.ya?ml)", cells[0])
        if not m and len(cells) > 5:
            m = re.search(r"([A-Za-z0-9_.-]+\.ya?ml)", cells[5])
        if m:
            found[m.group(1)] = (idx + 1, cells[2])
    return found


def collect_wrangler_crons(root: Path) -> dict[str, list[str]]:
    """Collect declared Cloudflare Worker cron expressions from wrangler configs."""
    by_rel_dir: dict[str, list[str]] = {}
    wranglers = sorted(
        set(
            list(root.rglob("wrangler*.toml"))
            + list(root.rglob("wrangler*.jsonc"))
            + list(root.rglob("wrangler*.json"))
        )
    )
    for path in wranglers:
        content = path.read_text(encoding="utf-8", errors="ignore")
        # Strip full-line comments before matching crons arrays.
        cleaned = "\n".join(
            l for l in content.splitlines() if not l.lstrip().startswith(("#", "//"))
        )
        m = re.search(r'["\']?crons["\']?\s*[:=]\s*\[(.*?)\]', cleaned, re.S)
        if not m:
            continue
        crons = re.findall(r'["\']([^"\']+)["\']', m.group(1))
        if not crons:
            continue
        rel_dir = path.parent.relative_to(root).as_posix() + "/"
        existing = by_rel_dir.setdefault(rel_dir, [])
        for expr in crons:
            if expr not in existing:
                existing.append(expr)
    return by_rel_dir


def collect_repo_timers(root: Path) -> list[str]:
    """Return sorted relative paths of all repository-shipped systemd .timer units."""
    return sorted(
        path.relative_to(root).as_posix()
        for path in root.rglob("*.timer")
        if ".git" not in path.parts and "node_modules" not in path.parts
    )


def extract_surface6_source_paths(text: str) -> list[str]:
    """Extract backticked pm-stack TypeScript entrypoint paths cited in Surface 6."""
    s6_start = text.find("## Surface 6")
    s7_start = text.find("## Surface 7")
    if s6_start < 0 or s7_start < 0 or s7_start <= s6_start:
        return []
    s6_text = text[s6_start:s7_start]
    paths = sorted(set(re.findall(r"`(pm-stack/[A-Za-z0-9_./-]+\.ts)`", s6_text)))
    return paths


def audit_live_repo_drift() -> int:
    """Print repo-verifiable Surface 4 and Surface 7 drift diagnostics."""
    text = REGISTRY.read_text(encoding="utf-8")
    lines = text.splitlines()

    # Surface 4 vs .github/workflows/*.yml
    wf_crons: dict[str, list[str]] = {}
    for wf in sorted(glob.glob(str(ROOT / ".github" / "workflows" / "*.y*ml"))):
        content = Path(wf).read_text(encoding="utf-8", errors="ignore")
        crons = extract_active_workflow_crons(content)
        if crons:
            wf_crons[Path(wf).name] = crons

    s4_listed = parse_surface4_workflows(lines)
    missing_s4 = sorted(set(wf_crons) - set(s4_listed))
    orphaned_s4 = sorted(set(s4_listed) - set(wf_crons))
    cadence_drifts_s4 = [
        (wf, crons, s4_listed[wf][1])
        for wf, crons in sorted(wf_crons.items())
        if wf in s4_listed and any(c not in s4_listed[wf][1] for c in crons)
    ]
    print(
        f"Surface 4: {len(wf_crons)} scheduled workflows on disk, {len(s4_listed)} listed"
    )
    print(f"  Missing from Surface 4 ({len(missing_s4)}): {missing_s4}")
    print(f"  Orphaned in Surface 4 ({len(orphaned_s4)}): {orphaned_s4}")
    print(
        f"  Cadence drifts in Surface 4 ({len(cadence_drifts_s4)}): {cadence_drifts_s4}"
    )

    # Surface 7 vs wrangler*.{toml,jsonc,json}
    s7_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 7"))
    s8_start = next(i for i, l in enumerate(lines) if l.startswith("## Surface 8"))
    s7_text = "\n".join(lines[s7_start:s8_start])
    wrangler_crons = collect_wrangler_crons(ROOT)
    missing_s7 = []
    for rel_dir, crons in sorted(wrangler_crons.items()):
        for expr in crons:
            if rel_dir not in s7_text or expr not in s7_text:
                missing_s7.append((rel_dir, expr))
    total_s7_crons = sum(len(v) for v in wrangler_crons.values())
    print(
        f"Surface 7: {total_s7_crons} wrangler cron triggers across {len(wrangler_crons)} Worker dirs"
    )
    print(f"  Missing from Surface 7 ({len(missing_s7)}): {missing_s7}")

    # Surface 2b/2c/2d vs repo-shipped *.timer files
    repo_timers = collect_repo_timers(ROOT)
    missing_timers = [rel for rel in repo_timers if Path(rel).name not in text]
    print(f"Surface 2 timers: {len(repo_timers)} .timer files on disk")
    print(f"  Missing from registry ({len(missing_timers)}): {missing_timers}")

    # Surface 6 cited TypeScript entrypoints
    s6_paths = extract_surface6_source_paths(text)
    missing_s6 = [rel for rel in s6_paths if not (ROOT / rel).exists()]
    print(f"Surface 6 entrypoints: {len(s6_paths)} cited pm-stack/*.ts files")
    print(f"  Missing on disk ({len(missing_s6)}): {missing_s6}")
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

    def test_surface4_workflow_parser_handles_both_row_formats(self):
        sample = [
            "## Surface 4 — GitHub Actions schedules (3 entries)",
            "| workflow | repo | cadence | state |",
            "| --- | --- | --- | --- |",
            "| `alpha.yml` | developing-today/code | `0 1 * * *` | active |",
            "| `beta` (`.github/workflows/beta.yml`) | developing-today/code | `0 2 * * *` | active |",
            "| `agents.yml` | dezren39/darwin-nix | `0 5 * * *` | active |",
            "## Surface 5 — Mac launchd jobs (0 entries)",
        ]
        parsed = parse_surface4_workflows(sample)
        self.assertEqual(sorted(parsed.keys()), ["alpha.yml", "beta.yml"])
        self.assertEqual(parsed["beta.yml"][1], "`0 2 * * *`")
        self.assertEqual(
            extract_active_workflow_crons(
                "  # - cron: '0 0 * * *'\n  - cron: '17 7 * * *'\n"
            ),
            ["17 7 * * *"],
        )

    def test_surface6_source_paths_exist(self):
        paths = extract_surface6_source_paths(self.text)
        self.assertGreaterEqual(len(paths), 10)
        for rel in paths:
            self.assertTrue(
                (ROOT / rel).exists(),
                f"Missing Surface 6 entrypoint path cited in registry: {rel}",
            )

    def test_collect_repo_timers_and_surface6_extractor(self):
        timers = collect_repo_timers(ROOT)
        self.assertGreater(len(timers), 0)
        self.assertTrue(all(t.endswith(".timer") for t in timers))
        sample = (
            "## Surface 6 — PM-stack process intervals (1 entry)\n"
            "| a | b | c | d | e | `pm-stack/aggregator/src/server.ts` |\n"
            "## Surface 7 — Cloudflare Worker cron triggers (0 entries)\n"
        )
        self.assertEqual(
            extract_surface6_source_paths(sample),
            ["pm-stack/aggregator/src/server.ts"],
        )


if __name__ == "__main__":
    if "--audit-drift" in sys.argv:
        raise SystemExit(audit_live_repo_drift())
    unittest.main()
