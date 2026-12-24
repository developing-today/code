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
# 12b7929ce0569 retired the automatic PR trigger. Keep the dormant
# stress job PR-only and enforce the active entry points separately.
if sorted(re.findall(r"^  ([a-z_]+):", triggers, re.MULTILINE)) != ["push", "schedule", "workflow_dispatch"]:
    raise SystemExit("expected main push, nightly and manual triggers only")
if not re.search(r"^  push:\n    branches: \[main\]\n(?=  [a-z]|$)", triggers, re.MULTILINE):
    raise SystemExit("every main push must run mcpx without path filters")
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
    raise SystemExit("manual budget override must remain available for all completed legs")
if "2,507–2,842 seconds" not in docs or "-timeout 65m" not in docs or "75m runner limit" not in docs:
    raise SystemExit("testing docs must record the measurement and selected budget")
if "-race -shuffle=$seed -count=3 -timeout" not in stress_pr:
    raise SystemExit("race, deterministic shuffle, or three e2e repetitions were removed")
if "if: github.event_name == 'pull_request'" not in stress_pr:
    raise SystemExit("stress-pr must remain PR-only and non-required")

print(f"stress-pr budget contract ok: Go {go_minutes}m; CI budget {budget_seconds}s; job {job_minutes}m")
PY
