# E2E Test Suite — Epics #32234 & #32235

Requirement-driven, opaque-box Tiers 1–4 end-to-end test suite covering:

- **Epic #32234**: Cloudflare git and PR replication (`github-ci`, `rehost_publish.py`, `hosted_seed_fleet.py`, `verify_rehost_clones.py`, `fleet-git-rehost`)
- **Epic #32235**: Fleet MCP OAuth enrollment (`mcpx` OAuth 2.1 + RFC 8707/7009 + bootstrap, `fleet-hosted` typed `fleet.*` MCP tools, rehost freshness fallback)

Zero external dependencies: uses only **Node 22+ stdlib** (`node:test`, `node:assert/strict`, `node:sqlite`, `node:crypto`, `node:http`, `node:module`) and **Python 3 stdlib** (`unittest`, `subprocess`, `json`, `tempfile`).

## How to Run

```bash
chmod +x tests/e2e/epic-32234-32235/run.sh
./tests/e2e/epic-32234-32235/run.sh --tier all
./tests/e2e/epic-32234-32235/run.sh --tier 1
./tests/e2e/epic-32234-32235/run.sh --tier 2
./tests/e2e/epic-32234-32235/run.sh --tier 3
./tests/e2e/epic-32234-32235/run.sh --tier 4
```

### Overriding Worktree / Repo Paths

By default, `harness/paths.mjs` and `harness/rehost_cli.py` auto-detect sibling worktrees (`m1-event-ingest`, `m2-rehost-sync`, `m3-rehost-query-api`, `m4-mcpx-oauth`, `m5-fleet-hosted-tools`, `m6-mcpx-fleet-route`, `m7-fleet-cli`) and fall back to `REPO_ROOT` once merged.

Override any path via env vars:

```bash
WORKTREE_M1=/path/to/m1 WORKTREE_M3=/path/to/m3 ./tests/e2e/epic-32234-32235/run.sh --tier all
```

Tests for unimplemented prerequisite milestones (e.g., M6 routing, M7 CLI integration, M8 onboarding doc) are explicitly marked `SKIP` with a reason rather than silently passing.

## Tiers

- **Tier 1 (`tier1/`)**: Isolated feature coverage across F1–F31.
- **Tier 2 (`tier2/`)**: Boundary, corner, and security cases (fail-closed validation, injection/XSS/traversal, replay burns, protected labels, SHA mismatch, forbidden tools, idempotency conflicts, hard 401/403 non-rotation, read-only outage refusal).
- **Tier 3 (`tier3/`)**: Cross-feature pairwise workflows (#32234 ingest→publish→serve chain, #32235 bootstrap→scoped tool→audit→revoke chain, cross-epic GitHub outage fallback chain).
- **Tier 4 (`tier4/`)**: Six realistic end-to-end scenarios (fixture git repo lifecycle, zero-PAT disposable cloud seat lifecycle, multi-seat disjoint isolation, rate-limit/ETag storm, delta chain cap fallback, `#3352` operator CLI strict argument parsing).

## Fidelity

Every test invokes the **real** Worker `fetch(request, env)` entrypoints or **real** Python operator scripts via subprocess against runtime-faithful backing stores (`FakeR2Bucket`, `FakeKVNamespace`, real `node:sqlite` D1/D1Gateway, real RSA/PKCS#8 keys & JWKS, stateful `GitHubSimulator`, real temporary bare git repos + local `rclone` shim + real loopback `git ls-remote`).

## Fleet Schedule & CI References

Automated test and worker verification schedules covering Epics #32234 and #32235 are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [github-ci-worker-tests.yml](../../../.github/workflows/github-ci-worker-tests.yml) — scheduled daily at `17 7 * * *` (UTC).
- [fleet-hosted-worker-tests.yml](../../../.github/workflows/fleet-hosted-worker-tests.yml) — scheduled daily at `29 7 * * *` (UTC).
- [mcpx-test.yml](../../../.github/workflows/mcpx-test.yml) — scheduled daily at `17 7 * * *` (UTC).
