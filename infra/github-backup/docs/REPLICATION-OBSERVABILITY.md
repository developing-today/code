# Cloudflare Git & PR Replication — Observability, Retention & Benchmarks (`#32234`)

**Epic**: [#32234](https://github.com/developing-today/code/issues/32234) (near-real-time branch & PR replication onto `git.security.cab`)
**Cross-epic consumer**: [#32235](https://github.com/developing-today/code/issues/32235) (`fleet-hosted` read-only mirror fallback & `fleet.enrollment.status` freshness)
**Companion docs**: [`CLOUDFLARE-REHOST-EVALUATION.md`](./CLOUDFLARE-REHOST-EVALUATION.md) (Workers vs `@cloudflare/containers` evaluation addendum), [`PR-METADATA-API.md`](./PR-METADATA-API.md) (PR detail, comments, reviews, and checks API), [`RUNBOOK.md`](./RUNBOOK.md)
**Last updated**: 2026-12-26

---

## 1. Replication Pipeline Overview

```text
GitHub App webhook events (9 events in infra/github-backup/config.json)
  ▼
github-ci [pkgs/github-ci/worker/]
  ├── X-GitHub-Delivery dedupe (D1: github_webhook_deliveries)
  ├── Non-default refs & delete tombstones (D1: github_mirror_refs)
  ├── Extended PR metadata (D1: github_mirror_pull_requests)
  ├── Coalescing retry/DLQ (D1: github_rehost_sync_queue)
  └── Admin repair / inspection: GET /admin/sync-queue, POST /admin/repair
        │
        ▼ (workflow_dispatch, per-repo concurrency coalescing)
.github/workflows/github-backup-rehost-sync.yml [infra/github-backup/bin/]
  ├── hosted_seed_fleet.py  (optional env-only token + eligible refs/pull/<N>/head)
  ├── rehost_publish.py     (fork/visibility isolation, immutable gen manifest,
  │                          bounded incremental delta pack, tombstones, SHA-256 readback)
  └── verify_rehost_clones.py (live clone verify + optional --check-api / --include-pull-refs)
        │
        ▼ (R2 bucket: fleet-git-rehost)
git.security.cab [infra/github-backup/rehost/worker/]
  ├── Read-only smart-HTTP v0 (heads, tags, eligible PR heads, base/delta pack select)
  └── Freshness-tagged JSON API: /api/v1/repos, /status, /refs, /pulls, /pulls/<N>, /pulls/<N>/{comments,reviews,checks}
        │
        ▼
Consumers: fleet::rehost_census (Rust CLI) & fleet-hosted HttpRehostClient (MCP read fallback)
```

---

## 2. Live Baseline Measurements (Pre-Rollout)

Recorded directly against live endpoints and GitHub Actions (`explorer_survey_1/handoff.md`, `2026-12-26T03:51–03:52Z`):

### 2.1 Live Service Versions & Repository Scale

| Surface / Repo                                                 | Live Measurement (2026-12-26)                                                       | Comparison / Notes                                                                                                 |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `https://git.security.cab/version`                             | `38b1341b0202d9067ec5ac929c1055ee5440b4ed`                                          | Last deploy: `fleet-git-rehost-deploy.yml` run `48927880391` (`2026-12-12T03:56Z`)                                 |
| `https://github-ci.developing-today.workers.dev/version`       | `a4b16364a20a9f6fced1a6c2d8af883c56cdd9b0`                                          | Last deploy: `github-ci-worker-deploy.yml` run `51841550681` (`2026-12-25T20:11Z`)                                 |
| `developing-today/code` (GitHub live)                          | **251 branches**, **55 open PRs**                                                   | Epic `#32234` originally cited **238 branches**, **57 open PRs**                                                   |
| `developing-today/code` (`git.security.cab` live)              | **223 `refs/heads`**, **102 `refs/tags`**, **0 `refs/pull/*`** (`319` refs summary) | HEAD `260ecb491a353eb704ebac1195270853a0a94696`, published `2026-12-25T12:46:24.192785Z` (~15h behind `e83bd713d`) |
| `developing-today/fleet` (`git.security.cab` live)             | `1 HEAD`, **80 `refs/heads`**                                                       | Previously omitted from `github-ci` `FLEET_REPOS` (fixed in M1)                                                    |
| `developing-today-forks/openchamber` (`git.security.cab` live) | **810** `git ls-remote` lines                                                       | Hosted publisher covers it; laptop `plan.json` remainder tracked separately under `#24149`                         |
| `developing-today-forks/opencode` (`git.security.cab` live)    | **1,292** `git ls-remote` lines                                                     | Largest ref count among the 4 `FLEET_REPOS`                                                                        |

### 2.2 Daily Full Publish Timing Baseline

`github-backup-hosted-publisher.yml` run `51786332767` (`2026-12-25T12:38:25Z`, `success`, `workflow_dispatch`, all 4 repos):

| Step                                            | Duration                                | Notes                                                   |
| ----------------------------------------------- | --------------------------------------- | ------------------------------------------------------- |
| **Total job duration**                          | **10m 10s** (`12:38:34Z` → `12:48:44Z`) | Includes daily R2 bundle upload leg                     |
| Reconstruct sources from GitHub                 | **80s**                                 | Unauthenticated `git clone --mirror` across all 4 repos |
| Publish & verify plain mirrors                  | **12s**                                 | Mirror validation                                       |
| Install `rclone`                                | **104s**                                | `apt-get install rclone` overhead on fresh runner       |
| Upload verified R2 bundles                      | **218s**                                | Daily cold-archive bundle leg (Drive step skipped)      |
| **Publish verified rehost packs** (all 4 repos) | **85s**                                 | Full `git pack-objects --all` + SHA-256 readback        |
| **Verify live rehost clones** (all 4 repos)     | **84s**                                 | Bare clone + exact `collect_refs()` equality            |

For the Workers vs `@cloudflare/containers` trade-off informed by these numbers, see [`CLOUDFLARE-REHOST-EVALUATION.md`](./CLOUDFLARE-REHOST-EVALUATION.md) (decision: keep Workers + R2 for serving and GitHub Actions for pack/manifest generation; defer Containers until on-demand `git diff`/repack exceeds precomputed manifest latency SLOs).

---

## 3. Key SLIs, SLOs & Alarm Thresholds

| SLI / Metric                            | Source / Field                                                           | Target / Default                                                                                                                      | Alarm / Action Threshold                                                                                              |
| --------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **Per-repo HEAD lag (event-driven)**    | `/api/v1/<owner>/<repo>/status` → `age_seconds` vs `stale_after_seconds` | `stale_after_seconds = 3600` (1h) for `source_provenance = "github-hosted-sync"`                                                      | `stale == true` (`age_seconds > 3600`), or `503 manifest_unavailable`                                                 |
| **Per-repo HEAD lag (daily fallback)**  | `/api/v1/<owner>/<repo>/status` → `age_seconds` vs `stale_after_seconds` | `stale_after_seconds = 93600` (26h) for `source_provenance = "github-hosted-daily"`                                                   | `stale == true` (`age_seconds > 93600`), matching `hosted_freshness.py` 26h SLO                                       |
| **`refs/pull/*` freshness & isolation** | `refs.json` / `/status` → `pull_refs_count`, `excluded_pull_refs_count`  | `pull_refs_count > 0` for active repos once `--include-pull-refs` enabled; **0** private/untrusted fork leaks                         | Unexpected drop to `0` when open PRs > 0, or any non-allowlisted fork ref advertised                                  |
| **Webhook delivery-ID dedupe rate**     | D1 `github_webhook_deliveries` (`status`, `received_at`)                 | Replays return `200 { ok: true, duplicate: true }` with zero double-write                                                             | Spike in `status = 'failed'` (retryable) rows or missing `X-GitHub-Delivery` headers                                  |
| **Sync queue depth & health**           | D1 `github_rehost_sync_queue` via `GET /admin/sync-queue`                | Statuses: `pending`, `running`, `retry`, `dead_letter`, `synced`; `attempts` < `max_attempts` (`5`); backoff `30s` base / `3600s` cap | Any repo in `dead_letter`; `pending` age > 15 min without dispatch; `dirty_refs_json == '["*"]'` (> `200` dirty refs) |
| **Incremental delta chain length**      | `refs.json` / `manifest.json` → `delta_chain_length`                     | `<= 4` (`DEFAULT_MAX_DELTA_CHAIN = 4`)                                                                                                | Auto-fallback to fresh `kind: "base"` full pack at `>= 4`                                                             |
| **Incremental delta pack ratio**        | `delta_pack_bytes / base_pack_bytes`                                     | `<= 0.50` (`DEFAULT_MAX_DELTA_RATIO = 0.50`)                                                                                          | Auto-fallback to fresh `kind: "base"` full pack when `delta_bytes > 0.50 * base_bytes`                                |
| **Tombstone table size**                | `refs.json` → `tombstones_count`                                         | Bounded at `DEFAULT_MAX_TOMBSTONES = 500`                                                                                             | Alert if truncated unexpectedly (signals mass ref delete or misconfigured mirror)                                     |
| **R2 generation & pack retention**      | `rehost_publish.py` pruning                                              | Active packs retained for **current + previous** generation only; `DEFAULT_MAX_RETAINED_GENERATIONS = 20` manifests                   | Unpruned orphan packs or R2 storage exceeding 2× baseline base-pack sum per repo                                      |

### Staleness Rule (IC-1)

All consumers (`fleet-git-rehost` Worker, `fleet-hosted` `HttpRehostClient`, and Rust `fleet::rehost_census`) apply the same conservative formula:

```text
stale = unparseable_or_missing(generated_at) || (now_ms - Date.parse(generated_at)) / 1000 > stale_after_seconds
```

Future timestamps clamp `age_seconds` to `0` and remain fresh.

---

## 4. Incremental vs Full Repack Budget & API Savings Analysis

### 4.1 Compute & Storage Budget Comparison

| Mode                                                                                            | Scope                                 | Estimated Runtime                                                                                 | Pack Bytes Published                                               | Safety Cap / Fallback                                                                                         |
| ----------------------------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| **Daily full publisher** (`github-backup-hosted-publisher.yml`)                                 | All 4 `FLEET_REPOS` + cold R2 bundles | ~10m 10s total (85s pack publish + 84s verify, measured in run `51786332767`)                     | 4 full `base` packs per day                                        | Keeps current + previous pack per repo; unchanged daily safety net                                            |
| **Event-driven single-repo full** (`github-backup-rehost-sync.yml`, `incremental: false`)       | 1 repo per coalesced dispatch         | ~2–4m (1-repo reconstruct + full pack + verify + `apt-get rclone`)                                | 1 full `base` pack                                                 | Safe on pre-M3 live Worker (single self-contained pack)                                                       |
| **Event-driven single-repo incremental** (`github-backup-rehost-sync.yml`, `incremental: true`) | 1 repo per coalesced dispatch         | Lower pack-upload bytes & CPU on small pushes (`rev-list --objects` excluding verified base OIDs) | Small `kind: "delta"` pack (or zero new packs on ref-only changes) | Automatic fallback to `kind: "base"` when chain `>= 4`, ratio `> 0.50`, missing base OID/object, or git error |

### 4.2 Expected GitHub API Call Savings

| Mechanism                                                     | Component                                                                                                                                                              | How It Reduces GitHub API Traffic                                                                                                                                                    |
| ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Conditional `If-None-Match` / `ETag` (`304 Not Modified`)** | `pkgs/github-ci/worker/src/github_http.ts` (`EtagCache`, `--etag-cache=PATH`) and `pkgs/fleet/hosted-worker/src/github.ts` (`MemoryEtagCache` max 256 / `KvEtagCache`) | Unchanged branch/PR/issue pages return `304` with zero payload transfer and preserve pagination `Link: rel="next"` headers.                                                          |
| **Rate-limit backoff**                                        | `computeRateLimitWaitMs` (`github_http.ts`) & `MAX_COOLDOWN_MS = 15m` (`fleet-hosted`)                                                                                 | Honors `Retry-After` and proactively pauses on `X-RateLimit-Remaining: 0` instead of burning quota on retries. Hard `401`/marker-less `403`/`404`/`422` never rotate tokens.         |
| **Event coalescing**                                          | `github_rehost_sync_queue` SQLite `json_each` dirty-ref union + workflow `concurrency: github-backup-rehost-sync-${repo}` (`cancel-in-progress: false`)                | Bursts of pushes/PR updates collapse into at most one queued sync run per repo instead of 1 workflow run per webhook.                                                                |
| **Replica-served census**                                     | `git.security.cab/api/v1/<owner>/<repo>/{status,refs,pulls}` + `fleet::rehost_census`                                                                                  | Census reads of **251 branches / 55 open PRs** (and growing) serve from edge JSON + R2 instead of paginating `api.github.com/repos/*/branches` and `/pulls` on every agent/CLI poll. |

### 4.3 R2 Retention Budget Cap

- `rehost_publish.py` uploads new packs **first** with SHA-256 read-back, then writes the immutable `generations/<gen_id>/manifest.json`, optional `pulls.json`, and finally the `refs.json` commit point (per-PR `pulls-meta/<number>.json` shards are exported separately by `export_pr_metadata.py` for `/pulls/<N>/{comments,reviews,checks}`; see [`PR-METADATA-API.md`](./PR-METADATA-API.md)).
- Only packs referenced by the **current** or **previous** generation are retained; older packs are pruned after `refs.json` read-back succeeds. This guarantees no active delta pack ever loses its base pack while capping active pack storage at **≤ 2×** the repo's pack footprint.
- Generation manifests are capped at `DEFAULT_MAX_RETAINED_GENERATIONS = 20` (pruned oldest-first by `(seq, timestamp, name)`), and tombstones are capped at `DEFAULT_MAX_TOMBSTONES = 500`.

---

## 5. Fixture-Repo E2E Drill Checklist & Reproduction Commands

The opaque-box E2E suite in `tests/e2e/epic-32234-32235/` exercises both epics using only Node 22+ stdlib and Python 3 stdlib (zero external dependencies):

### 5.1 Run the Full Suite or Individual Tiers

```bash
# Full suite (Tiers 1–4)
bash tests/e2e/epic-32234-32235/run.sh --tier all

# Individual tiers
bash tests/e2e/epic-32234-32235/run.sh --tier 1   # Feature contracts (F1–F31)
bash tests/e2e/epic-32234-32235/run.sh --tier 2   # Security invariants (rehost, github-ci, mcpx, fleet-hosted)
bash tests/e2e/epic-32234-32235/run.sh --tier 3   # Cross-component integration & outage fallback
bash tests/e2e/epic-32234-32235/run.sh --tier 4   # Fixture lifecycle, multi-seat, rate-limit/ETag, delta cap, strict CLI
```

### 5.2 Fixture-Repo Drill Coverage Checklist

| Drill Scenario                                           | Covered By                                                                                                                  | Expected Result                                                                                                                                 |
| -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Branch create / update / delete + tombstone preservation | `tier4/01_fixture_repo_lifecycle.test.mjs`, `tier1/01_github_ci_features.test.mjs`, `tier1/02_rehost_sync_features.test.py` | Deleted refs vanish from advertised refs/API by default, appear as tombstones (`include_tombstones=1`), and preserve last OID.                  |
| PR open / sync / close + fork/visibility isolation       | `tier3/01_32234_webhook_to_rehost.test.mjs`, `tier2/01_rehost_security.test.mjs`                                            | Same-repo & allowlisted public forks publish `refs/pull/<N>/head`; private/untrusted forks are excluded from both pack objects and API.         |
| Duplicate delivery ID & out-of-order event backfill      | `tier1/01_github_ci_features.test.mjs`, `tier2/02_github_ci_security.test.mjs`                                              | Replayed `X-GitHub-Delivery` returns `duplicate: true`; older timestamps cannot overwrite newer `github_mirror_refs` or `agent_repo_snapshots`. |
| Delta chain length & ratio cap fallback                  | `tier4/05_delta_chain_cap_fallback.test.py`                                                                                 | Automatic fallback to `kind: "base"` when `delta_chain_length >= 4` or `delta_bytes > 0.50 * base_bytes`; active base packs never pruned.       |
| Rate-limit `Retry-After` & ETag `304` storm              | `tier4/04_rate_limit_etag_storm.test.mjs`                                                                                   | Backoff respects `Retry-After`; unchanged responses reuse cached data via `304`.                                                                |
| Unauthorized / traversal / write refusal                 | `tier2/01_rehost_security.test.mjs`, `tier2/04_fleet_hosted_security.test.mjs`                                              | `git-receive-pack` returns `403`; path traversal/`%2f` rejected; invalid admin token returns `401`/`503`.                                       |
| Simulated GitHub outage read-only census                 | `tier3/03_cross_epic_outage_fallback.test.mjs`                                                                              | Reads degrade to `rehost_mirror` (`stale: true`, `read_only_mode: true`); mutating tools fail closed.                                           |
| Operator CLI strict arg parsing (`#3352`)                | `tier4/06_operator_cli_strict_args.test.py`                                                                                 | Unknown/missing/invalid flags exit `2` before any network/file/subprocess side effect.                                                          |

### 5.3 Per-Subsystem Targeted Verification Commands

```bash
# M1 (github-ci Worker + config.json)
npm --prefix pkgs/github-ci/worker run typecheck && npm --prefix pkgs/github-ci/worker test
python3 infra/github-backup/tests/test_app_setup_shape.py

# M2 (rehost publisher, auth fetch, verifier, workflow contract)
python3 infra/github-backup/tests/test_rehost_sync_features.py
python3 -I infra/github-backup/tests/test_hosted_seed_fleet_auth.py
python3 -I infra/github-backup/tests/test_verify_rehost_clones.py
python3 infra/github-backup/tests/test_rehost_sync_workflow.py
python3 -I infra/github-backup/tests/test_hosted_publisher_workflow.py

# M3 (fleet-git-rehost Worker)
npm --prefix infra/github-backup/rehost/worker test
python3 scripts/tests/test_fleet_git_rehost_auto_release.py

# M7 (Rust rehost census client)
CARGO_BUILD_JOBS=2 cargo test --manifest-path pkgs/fleet/Cargo.toml -p fleet --lib --no-default-features --features mcp-http rehost_census
```

---

## 6. Live Rollout Checklist

Complete these steps in order after merging the M1–M3 branches to `main`:

1. **Verify auto-release Worker deployments** (exact-SHA `/version`):
   - `https://github-ci.developing-today.workers.dev/version`
   - `https://git.security.cab/version`
2. **Update GitHub App webhook event subscriptions** to match `infra/github-backup/config.json` (`app.events`, total 9 events):
   - Existing: `issues`, `issue_comment`, `pull_request`, `push`, `repository`
   - Add: `create`, `delete`, `installation`, `installation_repositories`
3. **Provision `ADMIN_TOKEN` on `github-ci`** so operators can query `GET /admin/sync-queue` and trigger `POST /admin/repair` (currently fails closed with `503` when unset).
4. **Dispatch mode before M2+M3 incremental delta fix is verified live**:
   - Keep `.github/workflows/github-backup-rehost-sync.yml` at `incremental: false` (self-contained full `base` packs) until **all** of the following are verified:
     1. M3 `selectPack` enforces a **conjunctive** (`every`) `base_oids` check rather than an existential (`some`) check against client `have`s, and M2's `base_oids` / `covers_oids` contract matches cumulative or single-step deltas cleanly. _(Done; M2b `#32333` also guarantees a verified `kind: "full"` self-contained fallback pack covering `current_tip_oids` on incremental generations and preserves `parsed.wants` during missing-delta fallback in `fetchSelectedPack()`.)_
     2. A real multi-generation `git fetch` test (Gen 1 → Gen 2 → Gen 3 with stale, Gen-2 matching-delta, missing-delta fallback, fork-ref refusal, and atomic pointer retention clients) passes against packs selected by M3. _(Done hermetically in `infra/github-backup/rehost/worker/test/rehost-refs-packs.test.mjs`.)_
     3. M3's updated multi-pack serving is deployed and verified live on `git.security.cab`.
     4. **Live Gen-N benchmark gate**: run one manual `workflow_dispatch` of `.github/workflows/github-backup-rehost-sync.yml` with `incremental: true` on a disposable fixture / `developing-today/code`, and record the `--summary-json` metrics (`delta_pack_bytes`, `base_pack_bytes`, `full_fallback_pack_bytes`, `delta_chain_length`, `publish_elapsed_seconds`) plus verify duration and Worker response sizes against the §2.2 baseline (`85s` pack publish + `84s` live clone verify in run `51786332767`).
   - Only after those gates pass, switch dispatches to `incremental: true` and confirm `delta_chain_length` / `delta_pack_bytes` / `full_fallback_pack_bytes` / `publish_elapsed_seconds` metrics in `$GITHUB_STEP_SUMMARY`.
5. **Enable `verify_rehost_clones.py --check-api`** as a hard gate in `github-backup-rehost-sync.yml` after M3 deploys `/api/v1/<owner>/<repo>/status` to live `git.security.cab` (already implemented and unit-tested in M2).
6. **Wire `github-ci` dispatcher hook** to invoke `.github/workflows/github-backup-rehost-sync.yml` via `workflow_dispatch` with `repo` from `FLEET_REPOS` when `github_rehost_sync_queue` has `pending`/`retry` rows.
   - **Done 2026-12-26 (#32397)**: `pkgs/github-ci/worker/src/dispatch.ts` runs on the existing `*/5 * * * *` cron — due `pending`/`retry` rows for the workflow's repo allowlist are dispatched with `incremental: "false"` (step 4's hold), marked `running` with a per-generation dispatch record, and reconciled against the Actions runs API (success → `synced` for the dispatched generation; failure / no-run-past-grace / timeout → the queue's bounded-backoff transition). Auth is the fleet App (5612056) via the `GITHUB_APP_*` Worker secrets; absent the config the dispatcher no-ops. Note on step 2: the `github-ci` subscription is carried by the per-repo hooks (the backup App's webhook feeds the backup Worker, a different consumer), so `create`/`delete` were added to the repo hooks for `developing-today/code`, `developing-today/fleet` (new hook), `developing-today-forks/openchamber` and `developing-today-forks/opencode` in the same fix.
7. **Run live fixture-repo & `developing-today/code` benchmark comparison** against the baseline in §2 (`251` branches / `55` open PRs; run `51786332767` `85s` pack publish + `84s` verify), recording p50/p95 census latency and incremental pack byte savings.
8. **Keep `#24149` separate**: the open laptop `plan.json` remainder for `developing-today-forks/openchamber` (`github-backup-rehost.timer`, disabled `2026-12-05`) is independent of the hosted publisher and should remain tracked on `#24149`.
9. **Schedule registry hygiene**: `github-backup-rehost-sync.yml` is strictly `workflow_dispatch`-only (no `schedule:`). If a periodic repair cron is ever added, update `doc/fleet-schedule-registry.md` in the same PR.
