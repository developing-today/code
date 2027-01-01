#!/usr/bin/env bash
# Contract test for the mcpx PR stress job's Go timeout, runner limit, and CI budget.
# Usage: bash .github/scripts/mcpx-stress-budget-contract.test.sh (no arguments).
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: bash .github/scripts/mcpx-stress-budget-contract.test.sh" >&2
  exit 2
fi

python3 -I - <<'PY'
from pathlib import Path
import re

workflow = Path(".github/workflows/mcpx.yml").read_text()
docs = Path("pkgs/mcpx/docs/testing.md").read_text()
triggers = workflow.split("\non:\n", 1)[1].split("\nconcurrency:", 1)[0]
# The PR stress leg is dormant under the main-only CI policy. Keep its
# budget checks below and guard what can consume a runner today.
if set(re.findall(r"^  ([a-z_]+):", triggers, re.M)) != {"push", "schedule", "workflow_dispatch"}:
    raise SystemExit("mcpx requires main pushes, nightly and manual dispatch")
push = triggers.split("  push:\n", 1)[1].split("  schedule:", 1)[0]
if "    branches: [main]\n" not in push or "    paths:\n" not in push:
    raise SystemExit("mcpx push filtering missing")
from fnmatch import fnmatchcase
patterns = re.findall(r'^      - "([^"]+)"$', push, re.M)
def runs(*paths):
    return any(fnmatchcase(path, pattern) for path in paths for pattern in patterns)

audit = "2026-12-24T08-00-00Z_phase_id_phase12_exit_audit_rerun"
if not runs(f"doc/{audit}/{audit}.md"):
    raise SystemExit("the Phase 12 release audit must trigger exact-commit MCPX evidence")
unrelated = ("doc/other/report.md", "pkgs/id-explorer/player/player.mjs", "pkgs/id/apps/new/core/App.roc", "pkgs/id/book/index.md")
if runs(*unrelated):
    raise SystemExit("ID-only changes should not schedule the MCPX suite")
for changed in ("pkgs/mcpx/go.mod", "pkgs/mcpx/internal/helper.go",
                ".opencode/v2-profile/plugins/mcpx-session-v2/index.ts",
                ".github/workflows/mcpx.yml", ".github/scripts/mcpx-stress-budget-contract.test.sh",
                "go.work", "lib/default.nix", "flake.lock", "flake.nix"):
    if not runs(*unrelated, changed):
        raise SystemExit(f"missed shared or MCPX change: {changed}")
group = "${{ github.workflow }}-${{ github.event_name == 'push' && 'main' || github.run_id }}"
if "concurrency:\n  group: " + group + "\n  cancel-in-progress: false\n" not in workflow:
    raise SystemExit("only pending main pushes may coalesce")
budget_job = workflow.split("\n  budget:\n", 1)[1].split("    outputs:", 1)[0]
if "    if: ${{ !cancelled() }}" not in budget_job:
    raise SystemExit("record failed checks without scheduling budget jobs on cancellation")
basic = workflow.split("\n  test:\n", 1)[1].split("\n      - name:", 1)[0]
if "ref: ${{ github.event.pull_request.head.sha || github.sha }}" not in basic:
    raise SystemExit("queued basic tests must check out the event commit")
try:
    stress_pr = workflow.split("  stress-pr:\n", 1)[1].split("\n  stress-nightly:\n", 1)[0]
except IndexError as exc:
    raise SystemExit("stress-pr or stress-nightly job boundary missing") from exc

job_match = re.search(r"^\s+timeout-minutes:\s*(\d+)\s*$", stress_pr, re.MULTILINE)
go_match = re.search(r"go test \$e2e -race -shuffle=\$seed -count=3 -timeout (\d+)m", stress_pr)
budget_match = re.search(r"stress_pr_budget\s*=\s*(\d+)\s*\*\s*60", workflow)
if not job_match or not go_match or not budget_match:
    raise SystemExit("could not read stress job timeout, e2e timeout, or CI budget")

job_minutes = int(job_match.group(1))
go_minutes = int(go_match.group(1))
budget_seconds = int(budget_match.group(1)) * 60
if not go_minutes < job_minutes:
    raise SystemExit(f"Go timeout {go_minutes}m must be below job timeout {job_minutes}m")
if budget_seconds != go_minutes * 60:
    raise SystemExit("stress PR budget must match the Go timeout")
if job_minutes - go_minutes < 10:
    raise SystemExit("stress PR job must leave at least 10m after the Go timeout")
if "event != \"workflow_dispatch\"" not in workflow:
    raise SystemExit("manual budget override must remain available for eligible legs")
if "2,507–2,842 seconds" not in docs or "-timeout 65m" not in docs or "75m runner limit" not in docs:
    raise SystemExit("testing docs must record the measurement and selected budget")
if "-race -shuffle=$seed -count=3 -timeout" not in stress_pr:
    raise SystemExit("race, deterministic shuffle, or three e2e repetitions were removed")
if "if: github.event_name == 'pull_request'" not in stress_pr:
    raise SystemExit("stress-pr must remain PR-only and non-required")

if "legs = [l for l in legs if l[0] in OWNED_LEGS]" not in workflow:
    raise SystemExit("manual budget overrides must preserve the owned leg filter")

print(f"stress-pr budget contract ok: Go {go_minutes}m; CI budget {budget_seconds}s; job {job_minutes}m")
PY
