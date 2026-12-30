# `scripts/graph-hygiene/` — Idempotent P0–P3 Issue Graph Hygiene Toolkit (`PR-09`)

Pure Python 3.12 stdlib CLI and library implementing live GitHub GraphQL dependency/hierarchy inspection, Tarjan Strongly Connected Components (SCC) zero-cycle verification, hard safety-stop enforcement, and idempotent remediation for `developing-today/code` Playbook items `P0.2`–`P0.7`, `P1.1`–`P1.4`, `P3.1`–`P3.2`, and the Class [C] non-mutating ledger (`F14`).

## Layout

```text
scripts/graph-hygiene/
├── hygiene.py                     # Strict #3352 CLI entrypoint (0755, default --dry-run)
├── CLASS_C_LEDGER.md              # Human-readable Class [C] safety-stop & external blocker ledger
├── class_c_ledger.json            # Machine-readable Class [C] ledger (58 D5-a, 20 homes, 3 external, 10 PRs)
├── manifests/
│   └── p0_p3_manifests.json       # Declarative P0.2-P3.2 manifests (incl. 52 E.1 + 4 book gates + 7 E.2)
├── graph_hygiene/
│   ├── __init__.py
│   ├── models.py                  # IssueNode, LabelRef, GraphSnapshot, PlannedAction, AuditRecord
│   ├── graphql_client.py          # Manual cursor-paginated `gh api graphql --input -` client
│   ├── tarjan.py                  # Iterative Tarjan SCC cycle verifier + P1.1 #6073 inversion abort guard
│   ├── safety.py                  # 5-label safety stops, queue/* mirror guard, cooldown, batch cap
│   ├── manifests.py               # Manifest & Class [C] ledger loaders
│   ├── p0_blockers.py             # P0.2 (#14866), P0.5 (D2 & D5-c), P0.6 (in-progress violations)
│   ├── p0_audit.py                # P0.3 (#9434/#9443/#9491), P0.4 (#8581/#9084), P0.7 (Xaltha/rulesets)
│   ├── p1_edges.py                # P1.1 (#6073 flip), P1.2 (closed blockers), P1.3 (E.1/E.2), P1.4 (blocked)
│   ├── p3_hierarchy.py            # P3.1 (#1184 cap, closed parents, Design Mill), P3.2 (taxonomy/collisions)
│   └── executor.py                # Dry-run/apply engine, batch cap (1..25), JSON audit log writer
└── tests/
    ├── __init__.py
    ├── fixtures/sample_graph.json # Offline fixture covering P0/P1/P3/Class [C] scenarios
    ├── test_tarjan_and_guards.py
    ├── test_p0_modules.py
    ├── test_p1_p3_modules.py
    └── test_cli_and_executor.py
```

## Safety Guarantees & Policy Enforcement

1. **Operator Script Argument Contract (`#3352`):** All flags are parsed strictly up front via `argparse` before any subprocess, network, or filesystem I/O. Unknown flags, stray positional arguments, conflicting `--dry-run`/`--apply`, invalid `--batch-size` (must be `1..25`), or negative `--cooldown-minutes` fail immediately with exit code `2`.
2. **Dry-Run Default:** Every mutating subcommand defaults to `--dry-run`. Live GraphQL mutations require explicit `--apply` and are hard-capped at `--batch-size <= 25` mutations per invocation.
3. **5-Label Hard Safety Stop:** Issues/PRs carrying `held`, `user/owned`, `do-not-merge`, `do-not-auto-edit`, or `user/escalated` are never mutated automatically. Safety is evaluated **per endpoint**: every planned mutation evaluates the labels of the specific issue / child / co-endpoint it acts on — including CLOSED endpoints (closed sub-issues, closed blockers, closed parents), whose labels are fetched on their `IssueRef`s — never just the primary issue the plan is keyed on. A protected endpoint is excluded from the plan, with the exclusion recorded as an `audit_only` plan record naming the protecting labels; the executor re-checks every mutating action's co-endpoints as defense-in-depth (the `user/escalated` override is honored only for operator-confirmed P1.1 inversion-flip steps).
4. **`user/review` Guard:** `user/review` issues are never unilaterally closed or re-decided (audit/report only).
5. **Strict `queue/*` Supabase Mirror Guard:** `scripts/graph-hygiene/` **NEVER** adds or removes any `queue/*` label (`SafetyStopError`). Contradictions between `queue/*` and native graph truth emit `monitor_reconcile_needed` records for the fleet monitor/broker.
6. **`ProjectsV2` & Priority Protection:** Any `ProjectsV2` operation is explicitly rejected (`ProjectsV2ForbiddenError`). Legacy `priority/medium` / `priority/very-high` and nonexistent `status/waiting-ci` / `status/stale` labels are never added; `priority/*` and `expedite` are never overridden.
7. **Active-Lane Cooldown:** Any issue updated within the last `--cooldown-minutes` (default `15`) is skipped automatically.
8. **P1.1-Before-P1.3 & Tarjan SCC 0-Cycle Gate:** `simulate_edge_batch` runs iterative Tarjan SCC (detecting all cycles of length `>= 2` and self-loops) before and after every edge batch, and `check_lab_inversion_guard` hard-aborts (`InversionGuardError`, exit code `3`) if any batch attempts to wire `#6073 blockedBy #6067/#6068` before removing the inverted `#6067 blockedBy #6073/#6074/#6075` edges.
9. **Graceful Permission-Block Handling:** If the GitHub integration proxy returns `HTTP 403` / `FORBIDDEN` / `INSUFFICIENT_SCOPES` / `Resource not accessible by integration`, the executor records a structured audit report and exits cleanly with code `4` (zero tracebacks).

## CLI Usage

```bash
# 1. Read-only live Tarjan SCC check & graph hygiene metrics
python3 -B scripts/graph-hygiene/hygiene.py verify-dag

# 2. Dry-run P0 blocker alignment (P0.2, P0.5, P0.6)
python3 -B scripts/graph-hygiene/hygiene.py p0-blockers --dry-run --audit-log /tmp/p0b.json

# 3. Read-only forensic audit (P0.3 git proof on main, P0.4 #8581/#9084, P0.7 Xaltha/rulesets)
python3 -B scripts/graph-hygiene/hygiene.py p0-audit --repo-dir /path/to/code --dry-run

# 4. Dry-run P1 DAG integrity (P1.1 inversion guard, P1.2 closed blockers, P1.3 prose edges, P1.4 labels)
python3 -B scripts/graph-hygiene/hygiene.py p1-edges --dry-run

# 5. Controlled single-issue live P1.2 apply (capped at 1 mutation)
python3 -B scripts/graph-hygiene/hygiene.py p1-edges --prune-closed --only-issue 6284 --batch-size 1 --apply

# 6. Capped batch P3.1 #1184 closed sub-issue detachment (unblocks #9060; preserves OPEN sub-issues)
python3 -B scripts/graph-hygiene/hygiene.py p3-hierarchy --clean-1184 --batch-size 25 --apply

# 7. Read-only Class [C] safety-stop & external blocker ledger report (F14)
python3 -B scripts/graph-hygiene/hygiene.py class-c
```

### Exit Codes

| Code | Meaning                                                                       |
| ---: | ----------------------------------------------------------------------------- |
|  `0` | Success (read-only check, dry-run, or live apply with 0 cycles)               |
|  `2` | CLI argument or validation error (`#3352`)                                    |
|  `3` | Tarjan SCC cycle detected or P1.1 `#6073` inversion abort guard triggered     |
|  `4` | `PermissionBlockedError` (`HTTP 403` / `FORBIDDEN` / integration proxy block) |
|  `5` | Hard `SafetyStopError` or unexpected GraphQL/runtime error                    |

## Running the Offline Test Suite

All tests are pure Python 3.12 stdlib `unittest.TestCase` tests with zero network calls and zero writes inside the repository tree (all temporary files use `tempfile.TemporaryDirectory()`).

```bash
# Primary verification command (matches PR-09 verify_cmd)
PYTHONDONTWRITEBYTECODE=1 python3 -B -m unittest discover -s scripts/graph-hygiene -p "test_*.py"

# Pytest compatibility check (without leaving .pytest_cache behind)
PYTHONDONTWRITEBYTECODE=1 pytest -p no:cacheprovider -v scripts/graph-hygiene/
```

## Post-#18154 Live Census Baseline (2026-12-01)

Verified read-only against live `developing-today/code` GraphQL state on `2026-12-01T15:06Z` (recorded machine-readably under `manifests/p0_p3_manifests.json#live_census_baseline`):

| Graph Metric                                     | Nov 30 (`2026-11-30`) | Dec 1 (`2026-12-01T15:06Z`) | Delta / Status                         |
| ------------------------------------------------ | --------------------: | --------------------------: | -------------------------------------- |
| Open issues                                      |                 `752` |                       `713` | `-39`                                  |
| Open→Open native `blockedBy` edges               |                 `308` |                       `294` | `-14`                                  |
| Tarjan SCC cycles (`verify-dag`)                 |                   `0` |                         `0` | Clean                                  |
| Open issues with `CLOSED` native parent (P3.1)   |                  `58` |                         `0` | 100% cleared upstream                  |
| Stale `CLOSED` `blockedBy` edges / issues (P1.2) |          `123` / `55` |                 `39` / `30` | `-84` edges pruned; `39` remain        |
| Open-blocked missing `status/blocked` (P1.4)     |                  `44` |                        `25` | `-19`; `25` remain                     |
| Legacy colon `status:*` labels (P3.2)            |                 `138` |                        `55` | `55` `status:to-do` remain             |
| Strict multi-status collisions (P3.2)            |                  `39` |                         `3` | `-36` cleared upstream                 |
| `status/in-progress` with open blockers (P0.6)   |                   `7` |                         `1` | `#1400` umbrella only                  |
| `#1184` sub-issues total / `CLOSED` (P3.1 cap)   |   `100` (`95` closed) |         `100` (`95` closed) | Still at hard 100-cap blocking `#9060` |

- **Remaining Class [B] eligible mutations:** `238` (`p0_blockers`: `6`, `p1_edges`: `84`, `p3_hierarchy`: `148`), ready for capped `--apply` execution from a write-scoped seat.
- **Class [C] non-mutating audit ledger:** `91` entries (`class_c_ledger.json`).
- **Active hard safety-stop issues:** `35` (`user/escalated`: `29`, `user/owned`: `6`, `held`: `0`, `do-not-merge`: `0`, `do-not-auto-edit`: `0`).

## Fleet Schedule & CI References

Automated fleet delivery and GitHub CLI test schedules covering repository issue-graph tooling are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [fleet-delivery.yml](../../.github/workflows/fleet-delivery.yml) — scheduled every 30 minutes at `7,37 * * * *` (UTC).
- [gh-fleet-tests.yml](../../.github/workflows/gh-fleet-tests.yml) — scheduled daily at `47 7 * * *` (UTC).
