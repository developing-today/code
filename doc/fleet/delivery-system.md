# Fleet Delivery System — Architecture & Operations Reference

- **Status:** operational reference for milestone M7 ([#28200](https://github.com/developing-today/code/issues/28200))
- **Program:** unified delivery pipeline & version algebra ([epic #25896](https://github.com/developing-today/code/issues/25896), [spec #25899](https://github.com/developing-today/code/issues/25899))
- **Normative decisions:** [`FDR-0015`](../decisions/FDR-0015-unified-delivery-pipeline-program-decisions.md) (D1–D7), [`spec.md`](../2026-12-15T12-07-22Z_design_version-algebra/spec.md) (30 oracles), [`2026-12-19T12-40-00Z_github-permissions-and-bootstrap-secrets.md`](../2026-12-19T12-40-00Z_github-permissions-and-bootstrap-secrets.md)
- **Migration checklist:** [`migration-checklist.md`](migration-checklist.md) (machine-verified against [`deploy/units.json`](../../deploy/units.json) by [`scripts/delivery_checklist.py`](../../scripts/delivery_checklist.py))
- **Schedule registry:** [`doc/fleet-schedule-registry.md`](../fleet-schedule-registry.md) (Surface 4 tracks `.github/workflows/fleet-delivery.yml` fallback cron `7,37 * * * *`)

> **Single-path rule.** One automatic delivery path governs `main`: `.github/workflows/fleet-delivery.yml` (merged in PR [#28228](https://github.com/developing-today/code/pull/28228)). All specialized workflows (`fleet-self-release.yml`, `fleet-two-secret-proof.yml`, `tofu-cloudflare.yml`) expose `workflow_call` and `workflow_dispatch` only — never separate `push` or `schedule` triggers.

---

## 1. Architecture Overview

Every deployable change on `main` moves through one event-driven, coalesced, per-unit delivery pipeline built on immutable commit SHAs, affected-unit planning, build-once artifact reuse, independent per-unit promotion, immutable SemVer tags, and an orphan-ref release ledger (`refs/fleet/ledger`).

```mermaid
flowchart TD
    Push["push: branches [main]<br/>(paths-ignore non-deployable)"] --> Gate
    Sched["schedule: 7,37 * * * *<br/>(missed-event recovery)"] --> Gate
    Call["workflow_call / workflow_dispatch<br/>(source_ref, units, env, channel, mode, fleet_source)"] --> Gate

    Gate["gate job (tiny, no build runner)<br/>delivery-gate.py<br/>resolve immutable 40-hex SHA<br/>skip bot/record/no-op/superseded<br/>enforce main-head guard for production"]
    Gate -->|no work / already released| ExitNoOp["exit 0 (no build runner allocated)"]
    Gate -->|work queued| Boot

    Boot["bootstrap Fleet binary<br/>delivery-bootstrap-fleet.sh<br/>modes: latest-verified | pinned |<br/>current-ref-artifact | build-ref-remotely<br/>SHA-256 sidecar + API digest check"] --> Plan

    Plan["plan job<br/>fleet deploy plan --sha SHA<br/>compare each unit vs own last_released.input_hash<br/>expand shared sets, lockfiles, tooling, IaC, depends_on<br/>unmapped_policy: conservative (all)"]
    Plan -->|mode == plan-only| Summary["emit deploy-plan/v1 + timing summary"]
    Plan -->|affected units| Matrix

    subgraph BuildOnce["build-test matrix (fail-fast: false, cancel-in-progress: false)"]
        Matrix["build: &lt;unit&gt; once on GitHub-hosted Actions<br/>test against exact inputs<br/>upload artifact + SHA-256 + fleet-release-evidence/v1"]
    end

    Matrix --> Promote

    subgraph PromotePerUnit["promote matrix: serialized per (unit, environment)"]
        Promote["promote: &lt;unit&gt; -&gt; &lt;env&gt;<br/>delivery-promote-unit.sh<br/>verify dependency health &amp; artifact digest<br/>verify git ancestry (no older-over-newer)<br/>idempotent retry on CAS exit 4 only<br/>live version &amp; health check"]
    end

    Promote --> Commit["Atomic release transaction (FDR-0015 D1)<br/>fleet release / fleet pre-release<br/>1 repo/vX.Y.Z + passing &lt;unit&gt;/vX.Y.Z<br/>all pointing at immutable batch SHA<br/>annotated release-attestation:v1 + refs/fleet/ledger"]
    Commit --> Record["record job (FDR-0015 D2)<br/>post-promotion record commit mirroring version files<br/>(tag wins on disagreement; record commit is never deployed)"]
    Promote -. failed / skipped unit .-> Carry["carry-forward<br/>(input_hash stays at old baseline;<br/>picked up automatically in next batch)"]
```

### Design invariants

| Invariant                                                                               | Where enforced                                                      | Reference                  |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------- |
| One immutable `main` SHA resolved per batch                                             | `delivery-gate.py`, `fleet-self-release.yml`, `tofu-cloudflare.yml` | Request §2, FDR-0015 D2    |
| Never build or run test suites on laptops or sandboxes                                  | GitHub-hosted runners (`ubuntu-latest`) + Fleet runner policy       | Request §2                 |
| Build once, verify digest, reuse exact artifact at promote                              | `build-test` → `promote` SHA-256 check against sidecar & API digest | Request §2, M3/M4          |
| Fail-closed promotion (missing/stale evidence or failed live check never marks success) | `delivery-promote-unit.sh`, `fleet release` (exit `3`)              | Request §2, Spec §11       |
| One `repo/vX.Y.Z` per batch promotion transaction covering only passing units           | `fleet-release` tag engine                                          | FDR-0015 D1, Spec R-BUMP-6 |
| Non-`main` refs cannot quietly promote to `production`                                  | Workflow production guard (`target_sha == origin/main` head)        | Request §3, M0b §7         |
| No tag-triggered CI recursion                                                           | Tag-push triggers stay disabled per `.github/ci-policy.md`          | FDR-0015 D3                |

---

## 2. Event-Driven Wakeup, 15-Minute Coalescing, Concurrency & Recovery

### Wakeup & no-op gating

- **Primary trigger:** `push` to `branches: [main]` with `paths-ignore` filtering docs/research/teamwork files. Pushing non-deployable changes does not allocate build runners (FDR-0015 D3).
- **Tiny `gate` job:** `.github/scripts/delivery-gate.py` runs without Nix/Rust/build toolchains. It exits `0` immediately on:
  - bot or post-promotion record commits,
  - non-deployable diffs,
  - SHAs already processed/released, or
  - commits superseded inside the active coalescing window.
- **Scheduled recovery fallback:** `cron: "7,37 * * * *"` (tracked in [`doc/fleet-schedule-registry.md`](../fleet-schedule-registry.md) Surface 4; `gate` `timeout-minutes: 5`) exists solely to catch missed `push` webhook deliveries or queued work left behind by runner outages. When `main` has no unreleased deployable changes, the `gate` job exits before any build runner is allocated.
- **Reusable triggers:** `workflow_call` and `workflow_dispatch` expose explicit inputs:
  - `source_ref` (default `main`; `production` enforces `origin/main` head),
  - `units` (optional comma-separated unit filter),
  - `environment` / `channel` (`prerelease` | `production`),
  - `mode` (`plan-only` | `promote`),
  - `fleet_source` (`latest-verified` | `pinned` | `current-ref-artifact` | `build-ref-remotely`),
  - `fleet_ref` (tag, version, or SHA for `pinned` / `build-ref-remotely`),
  - `batch_window_minutes` (default `15`).

### Non-cancellation & promotion serialization

- **Batching window (15 minutes):** After 15 minutes, the next batch is allowed to start building and testing even while the prior batch is still finishing.
- **`cancel-in-progress: false` and `fail-fast: false`:** Runs do **not** continually cancel one another, and one failing unit matrix leg does **not** abort independent passing units.
- **Serialize only promotion per `(unit, environment)`:** `deploy/units.json` assigns every unit a `destination.serialize_key` (for example `fleet-hosted/production`). Two overlapping batches can build and test in parallel, but promotion locks strictly per `(unit, environment)`.
- **No older-over-newer overwrites:** Before promoting unit `u` at commit `SHA`, `delivery-promote-unit.sh` verifies git ancestry against the unit's current live/last-released commit. An older run is refused rather than overwriting a newer deployment.
- **Idempotent retries:** Re-running a delivery for identical `(unit, sha, artifact_digest, env)` returns the existing tag set as an idempotent no-op (Spec R-CON-3). On CAS tag-push races (`fleet release` exit `4`), the engine re-reads tags/ledger, recomputes `exactly-next`, and retries up to `--max-attempts` (default `8`). Semantic refusals (exit `3`) are never retried.

### Missed-event and queued-work recovery

| Scenario                                                                   | Recovery mechanism                                                                                                                                                                                                |
| -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GitHub drops a `push` event on `main`                                      | Next `schedule` (`7,37 * * * *`) wakeup runs `gate`, detects unreleased inputs vs `refs/fleet/ledger`, and starts a catch-up batch.                                                                               |
| A previous batch fails for unit `A` while unit `B` passes                  | `B` promotes and updates its `last_released.input_hash`; `A`'s `last_released.input_hash` stays behind, so the next batch automatically carries `A` forward.                                                      |
| A job crashes after pushing tags but before GitHub Release / ledger mirror | Re-run the exact same `fleet release` / `delivery-promote-unit.sh` command; already-landed identical tags are no-ops, and release/ledger convergence completes idempotently (check `tags_landed` in JSON output). |
| Post-promotion record commit collides with a concurrent push to `main`     | Record commit retries in a race-safe rebase/fast-forward loop (up to 8 attempts). Even if it lags briefly, the Git tag wins on disagreement (FDR-0015 D2).                                                        |
| Manual intervention needed for a stalled window                            | Dispatch `fleet-delivery.yml` with `mode=plan-only` to inspect the exact carry-forward plan before dispatching `mode=promote`.                                                                                    |

---

## 3. Affected-Unit Planning (`deploy/units.json` & `fleet-units`)

The versioned ownership and dependency registry lives in [`deploy/units.json`](../../deploy/units.json) (schema [`deploy/units.schema.json`](../../deploy/units.schema.json), `deploy-units/v1`, `map_version: 2`):

- **62 deployable units:** 31 `worker`, 14 `laptop-service`, 4 `pkg`, 3 `iac`, 3 `binary`, 3 `systemd-set`, 2 `android`, 1 `container`, 1 `pages` (`id-hosted-worker` and `ledger-svc` registered as `worker`; `record-only` count is now `0`).
- **10 declared exclusions** (review date `2027-03-01`): `cold-store-reaper`, `fleet-gh-cache`, `id-roc-kit-room-poc`, `id-worker-poc`, `message-bridge-cf11-drill-20261125-a1`, `nix-cache`, `pm-console-edge-init`, `private-laptop-bridge-smoke`, `queue-transport-alert`, `talos-basement-cluster`.
- **10 shared sets:** `toolchain.rust`, `nix.flake`, `ci.worker-release`, `pkgs.cf-wrangler`, `ci.delivery`, `registry.units`, `pm-stack.shared-schema`, `fleet.workspace`, `atlas-search.crates`, `id.core`.
- **Ignored globs:** `doc/**`, `planning/**`, `thoughts/**`, `*.md`, `**/*.md`.
- **Bot / mirror globs:** `pm-stack/platform/workers.json`, `PR_SERIES_MANIFEST.json`, `PR_SERIES_MANIFEST.md`.
- **Unmapped policy:** `unmapped_policy: "conservative"`, `unmapped_scope: "all"` — any unmapped non-ignored path triggers an explicit conservative selection of all units (or blocks with exit `3`), never a silent skip.

### How `fleet deploy plan` decides what runs

For every unit `u` at immutable commit `SHA`:

1. Computes `fu-hash/1` (`input_hash`) over `u`'s declared `paths` (minus `excludes`, keeping `keep_ignored`), `lockfiles`, `tooling`, `iac_inputs`, `uses_shared` sets, and transitive `depends_on` inputs.
2. Compares against **`u`'s own** `last_released.input_hash` from `refs/fleet/ledger` (exported as `deploy-records/v1`) or annotated Git tags — **never** just `HEAD~1` or the previous batch. In `.github/workflows/fleet-delivery.yml`, [`scripts/seed_delivery_baselines.py`](../../scripts/seed_delivery_baselines.py) (PR [#29014](https://github.com/developing-today/code/pull/29014)) seeds missing baselines from `pm-stack/platform/workers.json` and GitHub Releases while preserving existing ledger entries untouched (matching `kind == "worker"` strictly to avoid `mcpx`/`mcpx-worker` and `id-launchpad`/`id-launchpad-worker` collisions).
3. Carries forward any unit that failed, was skipped, or was never released on its current inputs.
4. Emits a deterministic `deploy-plan/v1` JSON plan explaining _why_ each unit was selected (direct path, shared set, lockfile, tooling, IaC input, dependency propagation, carry-forward, or unmapped policy).
5. Exit code `3` indicates `blocked` or `promote_allowed: false` while still printing the full plan JSON on stdout.

### Laptop pull-based convergence (`infra/fleet-converge/`)

For laptop-hosted targets ([#28199](https://github.com/developing-today/code/issues/28199)), [`infra/fleet-converge/`](../../infra/fleet-converge/README.md) (PR [#29008](https://github.com/developing-today/code/pull/29008)) ships the user-level `fleet-converge.service` + `fleet-converge.timer` (15-minute `OnUnitActiveSec`, `--dry-run` by default, explicit `--apply` cutover) and strict-argument installer `infra/fleet-converge/systemd/install-units.sh` (tested offline by `fleet-delivery.laptop-systemd`). Its paths are mapped under `infra-systemd-sets` in `deploy/units.json`.

---

## 4. Verification, Artifact Reuse, Live Health & Recovery

### Build once & digest-verified promote

1. `build-test` compiles each affected unit **once** from immutable `target_sha` on a GitHub-hosted runner, packages the artifact with a `.sha256` sidecar and `build-metadata.json`, and uploads it to workflow artifact storage (30-day retention for candidates, 7-day for bootstrap copies).
2. `test` downloads that exact artifact, verifies SHA-256 against both the sidecar and `build-metadata.json`, runs smoke/contract checks, and emits `fleet-release-evidence/v1` (`schema`, `unit`, `sha`, `artifact_digest`, `checks[]`, `outcome`, `destination`).
3. `promote` downloads the exact same artifact (never rebuilds), re-verifies SHA-256 verbatim, checks that `evidence` is fresh, complete, and green for `target_sha`, and promotes to the destination.

### Independent promotion & failure isolation

- A unit failure blocks **that unit** and its genuine transitive `depends_on` dependents only.
- Independent passing units proceed to promote in the same batch transaction.
- Shared gates (for example `toolchain.rust` or `ci.delivery`) explicitly list every affected unit via `fleet deploy plan --explain`.
- For **binary-only units** (`fleet`, `mcpx`, `id-shells`, `id-launchpad`, `pm-console-android`), "deploy" means publishing the verified binary and `.sha256` sidecar to the intended GitHub prerelease or release — not installing it onto a host.

### Live verification & fix-forward / recovery

- After promotion, each unit runs its registry-declared `verify` check (HTTP version/health probe for Workers/services, GitHub Release API asset digest check for binaries, post-apply empty-plan check `--require-empty` for OpenTofu IaC).
- If live verification fails, the unit is recorded as `verify-failed` (never marked `released` or `verified`) and carries forward into the next batch.
- **No rollbacks by re-tagging or force-pushing.** Tags are immutable (Spec R-TAG-3 / §11.1). Recovery is always **fix-forward**: land the fix (or revert commit) on `main`, let the next batch mint the next SemVer version, verify live health, and close out the incident.

---

## 5. SemVer Tagging Rules, `refs/fleet/ledger` & Grandfathering

Full normative grammar and 30 property-test oracles live in [`doc/2026-12-15T12-07-22Z_design_version-algebra/spec.md`](../2026-12-15T12-07-22Z_design_version-algebra/spec.md) and are implemented in `pkgs/fleet/crates/fleet-release` (PR [#28249](https://github.com/developing-today/code/pull/28249)).

### Tag grammar & domains

- **Major is pinned to `0`** (R-DOM-1). First deploy of any line with no clean tag initializes at `0.1.0` (§11.3).
- **Clean tags** (annotated with `release-attestation:v1`, `main` deploys only):
  - Repo line: `repo/v0.<minor>.<patch>` (`full` → minor bump; `standard` / `hotfix` / `unit-release` → patch bump).
  - Unit line: `<unit>/v0.<minor>.<patch>` (`feature` → minor bump; `fix` → patch bump; default `fix`).
- **Prerelease tags** (never marked `latest`, never satisfy a clean release claim):
  - `<unit>/v0.<minor>.<patch>-dev.<counter>+<branchslug>.g<sha40>.<actor>.dt<YYYYMMDDTHHMMSSZ>[.run<runid>.a<attempt>][.dirty]`
  - Build metadata field order is fixed (R-META-1); `dirty` builds are forbidden from deploying (R-PRE-5).
  - `counter` is computed solely from existing tags + ledger (R-PRE-2 / R-PRE-6): `1` if none, `prev + 1` if any intervening deploy occurred, else `prev` (idempotent redeploy).

### FDR-0015 D1 & D2 amendments

- **D1 — Batch transaction repo tag:** One `repo/vX.Y.Z` tag is minted per batch promotion transaction, covering **only** the units that passed in it. Its annotation lists every minted `<unit>/vX.Y.Z`. All tags of that transaction point at the **same immutable batch SHA**.
- **D2 — Post-promotion record commit:** Tags point at the immutable, verified batch SHA — never at an unbuilt post-hoc bump commit. Version files (`Cargo.toml`, `pkgs/mcpx/VERSION`, `release.properties`) are mirrored by a post-promotion record commit pushed race-safely. On any disagreement between a version file and a tag, **the tag wins**.

### `refs/fleet/ledger` (D4)

- Stored in the orphan Git ref `refs/fleet/ledger` (no laptop-local state):
  - `_meta.json` (`fleet-ledger-meta/v1`, monotonic `deploy_seq`),
  - `state/<unit>.json` (`fleet-ledger-state/v1`, `last_released` record with `version`, `tag`, `sha`, `input_hash`),
  - JSONL append-only attestation log mirroring `release-attestation:v1`.
- **Conflict rule:** If `refs/fleet/ledger` and annotated Git tags disagree, **the tag wins** and the disagreement is reported by `fleet release audit`. State can be rebuilt deterministically via `fleet release audit --rebuild-state`.

### Legacy grandfathering allowlist (§11.5, §13.8)

- **Grandfathered (commit-pinned exact match only):**
  - `mcpx/v0.1.0` at peeled commit `c90fcbc779c09c14d0769a2a1b2061c37e514221` (tag object `b42e7290caf41b1687723d4c8bdc62e23c2a677e`).
- **Ignored forever as non-conforming decoys (R-DOM-3):** `fleet-static-*`, `pm-console-android-v*`, `id-launchpad-v*`, bare `vX.Y.Z`, `archive/*`, baselines. They do not seed `lastClean(u)` for any SemVer line.

---

## 6. Configuration & Permissions

Full live API audit: [`doc/2026-12-19T12-40-00Z_github-permissions-and-bootstrap-secrets.md`](../2026-12-19T12-40-00Z_github-permissions-and-bootstrap-secrets.md) (PR [#28223](https://github.com/developing-today/code/pull/28223)).

### Token boundary matrix

| Operation                                               | `GITHUB_TOKEN` (default read-only) | Fleet App `5612056` token    | Chosen path                                                                                            |
| ------------------------------------------------------- | ---------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------ |
| Checkout, read API, download public release assets      | `contents: read` (default)         | n/a                          | Default `GITHUB_TOKEN`                                                                                 |
| Download prior workflow run artifact                    | Job-scoped `actions: read`         | n/a                          | Job-scoped `actions: read`                                                                             |
| Push immutable tag, create release, upload assets       | Job-scoped `contents: write`       | Yes                          | Job-scoped `contents: write` (or App token if downstream `on: release` trigger is required)            |
| Push post-promotion record commit to `main`             | Job-scoped `contents: write`       | Yes                          | Job-scoped `contents: write` (App token if commit must trigger CI)                                     |
| Trigger another workflow via `release` / `tag` / `push` | **No** (recursion guard)           | **Yes**                      | Prefer explicit `workflow_call` / `workflow_dispatch`; App token only where event chaining is required |
| Touch `.github/workflows/**`                            | **No**                             | **Yes** (`workflows: write`) | Fleet App token                                                                                        |
| Write repo variables / secrets / rulesets               | **No**                             | **No**                       | Not used by delivery path; state lives in tags, releases, version files, and `refs/fleet/ledger`       |
| Record GitHub Deployment status                         | Job-scoped `deployments: write`    | Yes                          | Job-scoped `deployments: write` on `promote` job only                                                  |

**Deterministic App selection in CI:** Always set `FLEET_GH_ORDER="app:developing-today"` in delivery jobs so `fleet gh` mints an installation token for App `5612056` from Bitwarden (`github-app.developing-today-fleet.private-key`) and never silently falls back to a personal token.

### Known environment protection caveats (M0b §5)

- **Reviewer-gated (block unattended 15-minute delivery):** `cloudflare-smoke-bootstrap`, `cloudflare-smoke-upload`, `github-ci-cloudflare-upload` (require `dezren39` approval).
- **No branch restriction (any ref can read secrets):** `copilot`, `desktop-commander-production`, `mcpx-production`. See H5 below.

---

## 7. Two-Secret Bootstrap Setup & Hands Items (H1–H6)

A full deploy is designed to bootstrap from **only two** operator-provided repository secrets:

| Secret                     | What it is                                             | Scope                                                                                                                                                      | How Fleet resolves it                                                                             |
| -------------------------- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `BWS_ACCESS_TOKEN`         | Bitwarden Secrets Manager machine-account access token | Read-only across projects containing `github-app.developing-today-fleet.private-key` and per-unit deploy credentials (Cloudflare, R2, Turso, signing keys) | Hosted runners have no local broker; Fleet falls back directly to `bws secret list` + key lookup. |
| `OP_SERVICE_ACCOUNT_TOKEN` | 1Password service-account token                        | Read-only on the vault named by `[secrets] op_vault` / `FLEET_OP_VAULT` (dual-write mirror of BWS)                                                         | `OpSource` client-chain-only lookup.                                                              |

**Clean-room proof workflow:** `.github/workflows/fleet-two-secret-proof.yml` (PR [#28245](https://github.com/developing-today/code/pull/28245)) passes **no** other secrets (`REPO_AUTOMATION_TOKEN`, `CLOUDFLARE_*` omitted), installs SHA-256-pinned `bws` and `op` from `scripts/muse/pinned-binaries.tsv`, anonymously downloads and verifies `fleet-static-21b528b`, and attempts App token minting. When either secret is absent it honestly emits `"status": "blocked-hands"` and `"ok": false` with exact `gh secret set` instructions (never false-passes).

Latest proof run: [run `51222473291`](https://github.com/developing-today/code/actions/runs/51222473291) (31s, artifact `fleet-two-secret-proof-51222473291-1`) — completed with **`status: "pass"`**, **`ok: true`**: anonymous HTTPS + sidecar + API digest verified (`fleet/v0.1.0-dev.1+...`, `sha256:e8e9fd6433fcf71f72670c43f3c020a30f3e7fe40df9913ffbdd7cceff4c545a`), `bws.ok: true` (`secret_count: 290`), `op.ok: true`, and `fleet_app.ok: true` (`order: "app:developing-today"`, `releases_read_ok: true`, `secrets_boundary_denied: true`, `user_endpoint_denied: true`). Prior pre-secret baseline run [`50505019139`](https://github.com/developing-today/code/actions/runs/50505019139) confirmed honest `blocked-hands` behavior.

### Hands items (only a person can perform these — M0b §9)

- **H1 — Set repo secret `BWS_ACCESS_TOKEN`:** **COMPLETED (2026-12-23T01:45:41Z)** — populated in memory from `bitwarden-secrets-manager-access-token.bws` via the Cloudflare secrets door and verified live in run [`51222473291`](https://github.com/developing-today/code/actions/runs/51222473291) (`290` secrets readable).
- **H2 — Set repo secret `OP_SERVICE_ACCOUNT_TOKEN`:** **COMPLETED (2026-12-23T01:45:42Z)** — populated in memory from `onepassword.service-account-token` via the Cloudflare secrets door and verified live in run [`51222473291`](https://github.com/developing-today/code/actions/runs/51222473291) (`op whoami` OK).
- **H3 — Confirm Fleet App `5612056` installation & key:** Settings → GitHub Apps → "developing.today fleet" → Configure: verify `contents`, `actions`, `pull_requests`, `workflows` write access on `developing-today/code`, and confirm `github-app.developing-today-fleet.private-key` in Bitwarden is current (not revoked).
- **H4 — Tag ruleset & immutable releases (recommended hardening):** Add a tag ruleset blocking update/deletion on `refs/tags/*` (bypass Fleet App) and consider enabling immutable releases.
- **H5 — Environment policies (if unattended):** Address the three reviewer-gated environments (`cloudflare-smoke-bootstrap`, `cloudflare-smoke-upload`, `github-ci-cloudflare-upload`) and add `main` branch restrictions to `copilot`, `desktop-commander-production`, and `mcpx-production`.
- **H6 — Check org/environment secret visibility:** Org owner runs `gh secret list --org developing-today` and inspects `repos/developing-today/code/environments/<name>/secrets` (sandbox token receives HTTP 403).

---

## 8. Fleet Bootstrap Choices & Self-Release Order

### Current verified bootstrap binary

- **Release tag:** [`fleet-static-21b528b`](https://github.com/developing-today/code/releases/tag/fleet-static-21b528b) (published `2026-12-19T15:07:07Z`)
- **Asset:** `fleet-x86_64-linux-musl` (29,679,976 bytes)
- **SHA-256 digest:** `sha256:4870e3b563fbfd5f8539c1b1b4c3b397e47ad8e6ca04392615c4deb4cf5ced7f`
- **Green build run:** [`50498085187`](https://github.com/developing-today/code/actions/runs/50498085187)
- **Bootstrap pin:** [`scripts/muse/bootstrap.sh`](../../scripts/muse/bootstrap.sh) (updated in PR [#28250](https://github.com/developing-today/code/pull/28250))

### Four bootstrap selection modes

| `bootstrap_source` / `fleet_source` | Behaviour                                                                                                                                                                                                        | Requires `bootstrap_ref` / `fleet_ref` |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| `latest-verified` _(default)_       | Selects newest non-draft release carrying both `fleet-x86_64-linux-musl` and `.sha256`, preferring SemVer `fleet/v*` over legacy `fleet-static-*`. Verifies SHA-256 against sidecar **and** GitHub API `digest`. | No                                     |
| `pinned`                            | Fetches the exact tag/version or `fleet-static-<sha7>` release and verifies both sidecar and API digest.                                                                                                         | Yes                                    |
| `current-ref-artifact`              | Reuses the `fleet-binary-<target_sha>` artifact built earlier in the workflow for the exact same commit, verifying sidecar SHA-256.                                                                              | No                                     |
| `build-ref-remotely`                | Resolves an already-verified bootstrap binary first; refuses to substitute an unverified candidate and instructs dispatching the remote build to produce a pinned release first.                                 | Yes                                    |

Every mode records `fleet-bootstrap/v1` JSON (`mode`, `version`, `tag`, `ref`, `sha256`, `verified_from`, `verified_at`, `credentials_mode`).

### Self-release order (`.github/workflows/fleet-self-release.yml`)

Fleet's first build never depends on an unpublished copy of itself:

1. **`bootstrap`:** Validates inputs, enforces `target_sha == origin/main` head for `channel=production`, downloads and SHA-256-verifies the **already verified** bootstrap Fleet binary.
2. **`build`:** Builds `.#fleet-static` once from immutable `target_sha` using Nix + Actions cache, checks static linkage and `fleet capabilities` (`bridge`, plus `deploy` when `fleet-units` exists and `release` when `fleet-release` exists), uploads `fleet-binary-<target_sha>`.
3. **`test`:** Downloads that exact candidate artifact, re-verifies SHA-256 verbatim, runs isolated-`HOME` smoke tests (`--help`, `version`, `capabilities`, and `deploy registry check` when available), emits `fleet-release-evidence/v1`.
4. **`publish`** (`mode=publish` only): Re-verifies both bootstrap and candidate SHA-256 digests and the production `main`-head guard, then uses the **bootstrap** binary (never the unpublished candidate) to publish `fleet-x86_64-linux-musl` + `.sha256` and verifies the live release asset digest matches verbatim.

---

## 9. Timing Metrics & 15-Minute SLO Reporting

Every delivery run separates latency into distinct fields (never merged into one opaque duration):

| Metric         | Meaning                                                                     | Source                                                       |
| -------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `batch_wait_s` | Coalescing window wait between commit landing on `main` and batch dispatch  | `delivery-gate.py` / `delivery-timing-report.py`             |
| `queue_s`      | Runner queue delay from job creation to runner start                        | GitHub Actions job timestamps / `fleet.delivery-evidence/v1` |
| `build_s`      | Compile & package time (`build:` jobs)                                      | Step timer / `build-metadata.json`                           |
| `test_s`       | Verification & smoke-suite time (`test:` jobs)                              | Step timer / `fleet-release-evidence/v1`                     |
| `deploy_s`     | Promotion, tag/ledger push, and release asset upload time (`promote:` jobs) | Step timer                                                   |
| `verify_s`     | Post-promotion live health / digest verification time                       | Step timer                                                   |
| `wall_s`       | End-to-end elapsed wall time (`sla_15min_met`: boolean)                     | `delivery-timing-report.py` / `scripts/delivery_evidence.py` |

**SLO rule:** Aim to start delivery within 15 minutes of deployable changes reaching `main`, and aim to deploy within that window when builds and tests finish in time — **never skip checks to hit the 15-minute target**.

---

## 10. Copy-Paste CLI Commands & Troubleshooting

### Affected-unit planning & registry validation

```bash
# Validate deploy/units.json schema and full repo path coverage
fleet deploy registry check --repo . --registry deploy/units.json --format json

# Compute deterministic affected-unit plan for an immutable SHA
SHA="$(git rev-parse origin/main)"
fleet deploy plan --sha "$SHA" --repo . --registry deploy/units.json --format text --explain

# Plan only specific units without expanding dependents (dry planning)
fleet deploy plan --sha "$SHA" --units fleet,tofu-cloudflare --no-dependents --format json
```

### Version algebra, release & ledger operations (`fleet-release`)

```bash
# Inspect version lines and next version for a unit (read-only)
fleet version --unit fleet --next --class fix --format json
fleet version --lines --format json

# Compute derived local build version (never compiles locally; exits 3 if dirty)
fleet build --unit fleet --format json

# Dry-run a clean release promotion from verified evidence
fleet release --unit fleet --sha "$SHA" --evidence evidence.json \
  --class fix --env production --channel production --dry-run --format json

# Mint a prerelease only (never clean tags, never marks latest)
fleet pre-release --unit fleet --sha "$SHA" --evidence evidence.json \
  --dry-run --format json

# Inspect release records or audit refs/fleet/ledger against annotated tags
fleet release records --source auto --format json
fleet release audit --format json
fleet release audit --rebuild-state --format json
```

### Evidence verifier & migration checklist

```bash
# Verify committed 62-unit migration checklist matches deploy/units.json
python3 -I scripts/delivery_checklist.py --check doc/fleet/migration-checklist.md --registry deploy/units.json

# Regenerate checklist with collected fleet.delivery-evidence/v1 JSON
python3 -I scripts/delivery_checklist.py --registry deploy/units.json \
  --evidence evidence.json --out doc/fleet/migration-checklist.md

# Run checklist unit & property tests
python3 -I scripts/test_delivery_checklist.py

# Validate independent delivery evidence index
python3 -I scripts/delivery_evidence.py check --evidence evidence.json --schema scripts/delivery_evidence.schema.json
```

### Dispatching reusable workflows

```bash
# Validate Cloudflare OpenTofu config (non-destructive)
gh workflow run tofu-cloudflare.yml -R developing-today/code \
  -f source_ref=main -f mode=validate -f environment=production

# Run clean-room two-secret bootstrap proof
gh workflow run fleet-two-secret-proof.yml -R developing-today/code

# Dry-run Fleet self-release (prerelease, plan-only)
gh workflow run fleet-self-release.yml -R developing-today/code \
  -f source_ref=main -f mode=plan-only -f channel=prerelease -f bootstrap_source=latest-verified
```

### Troubleshooting guide (exit codes & recovery)

| Exit code | Meaning                                                                                                                                                          | Action                                                                                         |
| --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `0`       | Success or idempotent no-op                                                                                                                                      | No action needed.                                                                              |
| `2`       | Usage error (unknown/abbreviated/duplicate/valueless flag, stray positional, invalid JSON/schema)                                                                | Fix CLI invocation or input JSON; script refused before any side effect (#3352).               |
| `3`       | Fail-closed refusal (non-`main` ref for production, missing/stale evidence, unmapped `blocked`, dirty build, tag mismatch, non-`0` major, or audit disagreement) | Inspect stdout JSON / stderr reason; do **not** retry blindly. Fix input/evidence and re-run.  |
| `4`       | Retryable CAS contention (`refs/tags/*` or `refs/fleet/ledger` moved concurrently)                                                                               | Re-run; `fleet release` re-reads tags/ledger and retries up to `--max-attempts` (default `8`). |
| `5`       | Backend / GitHub API sync error after partial tag landing                                                                                                        | Inspect `tags_landed` in JSON output and re-run the same command to converge idempotently.     |

Common symptoms:

- **`two-secret proof` reports `blocked-hands`:** Expected until operator completes hands items H1 (`BWS_ACCESS_TOKEN`) and H2 (`OP_SERVICE_ACCOUNT_TOKEN`).
- **`production guard refused: target_sha != origin/main head`:** A manual dispatch or `workflow_call` attempted to promote a non-head or non-`main` ref to `production`. Use `channel=prerelease` or dispatch against `origin/main` head.
- **`workflow-lint` fails on unrelated workflows:** Check the exact file name in `actionlint` output; as of run `50505023631`, pre-existing failures are in `fleet-hosted-kv-nonprod.yml` (shellcheck SC2034/SC2155) and `id-explorer-deploy.yml` (unexpected `queue: max` key).

---

## 11. Live PRs, Runs, Releases & Linked Issues

> Every status below reflects verified GitHub state as of 2026-12-23T02:18Z.

### Program PRs & releases

| Milestone                                                                          | PR                                                                                                                                                                                                                                                                                                                                                                                       | Status | Notes / Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| M0a `fleet-static` fix                                                             | [#28179](https://github.com/developing-today/code/pull/28179), [#28224](https://github.com/developing-today/code/pull/28224)                                                                                                                                                                                                                                                             | MERGED | Added `git` to nix `checkTools`; heap-allocated 1 MiB backup buffers. Green run [`50498085187`](https://github.com/developing-today/code/actions/runs/50498085187) published [`fleet-static-21b528b`](https://github.com/developing-today/code/releases/tag/fleet-static-21b528b) (`sha256:4870e3b563fbfd5f8539c1b1b4c3b397e47ad8e6ca04392615c4deb4cf5ced7f`).                                                                                                                                                                                                                             |
| M0b permissions report                                                             | [#28223](https://github.com/developing-today/code/pull/28223)                                                                                                                                                                                                                                                                                                                            | MERGED | Live audit of `GITHUB_TOKEN`, Fleet App `5612056`, environments, secrets, and H1–H6.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| M0d FDR-0015                                                                       | [#28180](https://github.com/developing-today/code/pull/28180)                                                                                                                                                                                                                                                                                                                            | MERGED | Program decisions D1–D7 recorded in [`doc/decisions/FDR-0015-unified-delivery-pipeline-program-decisions.md`](../decisions/FDR-0015-unified-delivery-pipeline-program-decisions.md).                                                                                                                                                                                                                                                                                                                                                                                                       |
| M1 unit map & planner                                                              | [#28242](https://github.com/developing-today/code/pull/28242)                                                                                                                                                                                                                                                                                                                            | MERGED | `deploy/units.json`, `fleet-units`, `fleet deploy`. Green `fleet-rust-tests` run [`50499546673`](https://github.com/developing-today/code/actions/runs/50499546673). Closes [#28186](https://github.com/developing-today/code/issues/28186).                                                                                                                                                                                                                                                                                                                                               |
| M2 release engine                                                                  | [#28249](https://github.com/developing-today/code/pull/28249)                                                                                                                                                                                                                                                                                                                            | MERGED | `fleet-release`, `refs/fleet/ledger`, grandfathering, CLI built-ins. Green `fleet-rust-tests` run [`50503806892`](https://github.com/developing-today/code/actions/runs/50503806892) (3,456 passed, 0 failed, 1 ignored). Closes [#28185](https://github.com/developing-today/code/issues/28185), [#28187](https://github.com/developing-today/code/issues/28187).                                                                                                                                                                                                                         |
| M3 delivery workflow                                                               | [#28228](https://github.com/developing-today/code/pull/28228)                                                                                                                                                                                                                                                                                                                            | MERGED | `fleet-delivery.yml`, `delivery-gate.py`, `delivery-bootstrap-fleet.sh`, `delivery-promote-unit.sh` (wired to M5 adapters), `delivery-timing-report.py`.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| M4 self-release & two-secret proof                                                 | [#28245](https://github.com/developing-today/code/pull/28245)                                                                                                                                                                                                                                                                                                                            | MERGED | `fleet-self-release.yml` and `fleet-two-secret-proof.yml`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| M5-IaC OpenTofu pipeline                                                           | [#28246](https://github.com/developing-today/code/pull/28246)                                                                                                                                                                                                                                                                                                                            | MERGED | `tofu-cloudflare.yml`, `infra/cloudflare/import_inventory.py`, `.github/scripts/check-tofu-plan-safe.py`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| M5-Adapters                                                                        | [#28252](https://github.com/developing-today/code/pull/28252)                                                                                                                                                                                                                                                                                                                            | MERGED | `delivery-worker-release.sh` (12/12), `delivery-binary-release.sh` (11/11), `scripts/laptop_converge.py` (7/7 + 40 PBT).                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| M5-Workers-Audit                                                                   | [#28253](https://github.com/developing-today/code/pull/28253)                                                                                                                                                                                                                                                                                                                            | MERGED | `deploy/workers-migration-matrix.json` (38 entries), `doc/2026-12-19T15-30-00Z_workers-migration-audit.md`, `deploy/test_workers_matrix.py` (5/5).                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| M7 docs & checklist                                                                | [#28251](https://github.com/developing-today/code/pull/28251)                                                                                                                                                                                                                                                                                                                            | MERGED | `doc/fleet/delivery-system.md`, `scripts/delivery_checklist.py` (19/19), `doc/fleet/migration-checklist.md` (60/60).                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| E2E evidence verifier                                                              | [#28227](https://github.com/developing-today/code/pull/28227)                                                                                                                                                                                                                                                                                                                            | MERGED | `scripts/delivery_evidence.py`, `scripts/delivery_evidence.schema.json`, `scripts/test_delivery_evidence.py` (18/18, 22/22 mutants killed).                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Live fixes & pin bumps                                                             | [#28250](https://github.com/developing-today/code/pull/28250), [#28259](https://github.com/developing-today/code/pull/28259), [#28260](https://github.com/developing-today/code/pull/28260), [#28261](https://github.com/developing-today/code/pull/28261), [#28265](https://github.com/developing-today/code/pull/28265), [#28277](https://github.com/developing-today/code/pull/28277) | MERGED | E2BIG temp-file fixes, SC2055 cleanup, `tofu fmt`, `pm-console-edge` `/console/health` + `#28192`–`#28199` links, `fleet-delivery-tests.yml` (10 suites), multicall `fleet` symlink, `reuse_build_run_id`, `safe="/"` tag URL-encoding, `plan-only` 0-runner guard, `requested` unit filter, `AUTO_PROMOTE` gate, `bootstrap.sh` pin → `fleet-static-89c26ff`.                                                                                                                                                                                                                             |
| Round 2 (2026-12-22): parity, seeder, IaC perms, laptop systemd, 62-unit checklist | [#29008](https://github.com/developing-today/code/pull/29008), [#29009](https://github.com/developing-today/code/pull/29009), [#29012](https://github.com/developing-today/code/pull/29012), [#29014](https://github.com/developing-today/code/pull/29014), [#29016](https://github.com/developing-today/code/pull/29016), [#29036](https://github.com/developing-today/code/pull/29036) | MERGED | Synced `voice-line` commit in `workers-migration-matrix.json` (`#29009`); added Cloudflare API permission-boundary probing + `permission-boundary.json` to `tofu-cloudflare.yml` (`#29012`); added `scripts/seed_delivery_baselines.py` + wired into `fleet-delivery.yml` (`#29014`); added `infra/fleet-converge/` systemd timer + installer + `fleet-delivery.laptop-systemd` suite (`#29008`); regenerated `doc/fleet/migration-checklist.md` for 62 units / `map_version=2` (`#29016`); mapped `infra/fleet-converge/**` under `infra-systemd-sets` in `deploy/units.json` (`#29036`). |
| Round 3 (2026-12-23): two-secret setup, `bws`/`op` CI wiring, CF rulesets fix      | [#29195](https://github.com/developing-today/code/pull/29195), [#29199](https://github.com/developing-today/code/pull/29199)                                                                                                                                                                                                                                                             | MERGED | Populated `BWS_ACCESS_TOKEN` & `OP_SERVICE_ACCOUNT_TOKEN` in repo secrets; put SHA-256 pinned `bws`/`op` on `PATH` across `fleet-two-secret-proof.yml`, `fleet-two-secret-proof.sh`, `tofu-cloudflare.yml`, and `fleet-delivery.yml` (`#29195`); switched Cloudflare `/zones/{id}/rulesets` to `probe_result` to avoid HTTP 400 on `per_page=100` (`#29199`).                                                                                                                                                                                                                              |

### Verified live releases, tags & ledger

- **Bootstrap static release (M1+M2):** [`fleet-static-89c26ff`](https://github.com/developing-today/code/releases/tag/fleet-static-89c26ff) — `sha256:e8e9fd6433fcf71f72670c43f3c020a30f3e7fe40df9913ffbdd7cceff4c545a` (30,564,744 bytes, artifact `17317603072`).
- **First Fleet SemVer prerelease (self-published by `fleet pre-release`):** [`fleet/v0.1.0-dev.1+main.g89c26ffd39f27195866ee540bcd189f3c93856d9.dezren39.dt20261219T161549Z.run50509563946.a1`](https://github.com/developing-today/code/releases/tag/fleet/v0.1.0-dev.1%2Bmain.g89c26ffd39f27195866ee540bcd189f3c93856d9.dezren39.dt20261219T161549Z.run50509563946.a1) — same `sha256:e8e9fd6433fcf71f72670c43f3c020a30f3e7fe40df9913ffbdd7cceff4c545a`.
- **Paired repo tag (same commit `89c26ffd39f27195866ee540bcd189f3c93856d9`, annotated peel pair):** `repo/v0.1.0-dev.1+main.g89c26ffd39f27195866ee540bcd189f3c93856d9.dezren39.dt20261219T161549Z.run50509563946.a1`.
- **Atomic orphan-ref ledger:** `refs/fleet/ledger` → `d910ddea3d97958c938f2348032f1c3e18cb66de`.

### Live verification runs

| Run                                                                                | Workflow                 | Status                                              | Detail                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ---------------------------------------------------------------------------------- | ------------------------ | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`50498085187`](https://github.com/developing-today/code/actions/runs/50498085187) | `fleet static release`   | `completed / success`                               | Published `fleet-static-21b528b`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| [`50499546673`](https://github.com/developing-today/code/actions/runs/50499546673) | `fleet-rust-tests`       | `completed / success`                               | M1 `fleet-units` & CLI tests                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| [`50503806892`](https://github.com/developing-today/code/actions/runs/50503806892) | `fleet-rust-tests`       | `completed / success`                               | M2 `fleet-release` (3,456 passed, 0 failed)                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| [`50505016920`](https://github.com/developing-today/code/actions/runs/50505016920) | `tofu-cloudflare`        | `completed / success`                               | `tofu-cloudflare (production / validate)` green (OpenTofu v1.13.12)                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| [`50505021487`](https://github.com/developing-today/code/actions/runs/50505021487) | `fleet-self-release`     | `completed / failure` (build `success`)             | Built `fleet-static (89c26ff)` artifact `17317603072` (`HAS_DEPLOY=true`, `HAS_RELEASE=true`); smoke caught `argv[0]` symlink                                                                                                                                                                                                                                                                                                                                                                                       |
| [`50509186729`](https://github.com/developing-today/code/actions/runs/50509186729) | `fleet-self-release`     | `completed / success`                               | Reused artifact `17317603072` (no rebuild, 2m18s); published `fleet-static-89c26ff`                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| [`50509563946`](https://github.com/developing-today/code/actions/runs/50509563946) | `fleet-self-release`     | `completed / success`                               | Bootstrapped from `fleet-static-89c26ff`; minted `fleet/v0.1.0-dev.1+...`, `repo/v0.1.0-dev.1+...`, `refs/fleet/ledger` (P8, X1, X12, X13)                                                                                                                                                                                                                                                                                                                                                                          |
| [`50509566464`](https://github.com/developing-today/code/actions/runs/50509566464) | `fleet-two-secret-proof` | `completed / success` (`blocked-hands`)             | Pre-secret baseline: anonymous HTTPS + digest + `argv[0]` symlink verified; waited on H1/H2 secrets                                                                                                                                                                                                                                                                                                                                                                                                                 |
| [`50509569146`](https://github.com/developing-today/code/actions/runs/50509569146) | `fleet-delivery-tests`   | `completed / success`                               | All 10 offline test suites green on `main`                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| [`50510311929`](https://github.com/developing-today/code/actions/runs/50510311929) | `fleet-delivery`         | `completed / failure` (expected X3 guard)           | Refused non-`main` `production` `promote` in `gate` (exit 3), 0 build runners allocated                                                                                                                                                                                                                                                                                                                                                                                                                             |
| [`50511286671`](https://github.com/developing-today/code/actions/runs/50511286671) | `fleet-delivery`         | `completed / success`                               | `plan-only` end-to-end: `gate` (17s) → `bootstrap-fleet` (`fleet/v0.1.0-dev.1+...`, 16s) → `plan` (`refs/fleet/ledger`, 30s) → `record` (`timings.json`, `unclassified_jobs: []`, 15s); 0 build runners (X4, X8)                                                                                                                                                                                                                                                                                                    |
| [`50511397263`](https://github.com/developing-today/code/actions/runs/50511397263) | `fleet-delivery`         | `completed / success`                               | Auto `push: main` no-op exit in `gate`: all downstream jobs skipped, 0 build runners (P1)                                                                                                                                                                                                                                                                                                                                                                                                                           |
| [`51038253939`](https://github.com/developing-today/code/actions/runs/51038253939) | `tofu-cloudflare`        | `completed / failure` (pre-BWS permission boundary) | Pre-BWS `import-check`: 21 granted / 10 HTTP 403 (`repo-secrets` token lacked zone DNS/rulesets/certs scopes)                                                                                                                                                                                                                                                                                                                                                                                                       |
| [`51039483764`](https://github.com/developing-today/code/actions/runs/51039483764) | `fleet-delivery-tests`   | `completed / success`                               | All **12/12** offline test suites green on `main` (40s), including `workers-matrix`, `baseline-seeder`, and `laptop-systemd`                                                                                                                                                                                                                                                                                                                                                                                        |
| [`51039477504`](https://github.com/developing-today/code/actions/runs/51039477504) | `fleet-delivery`         | `completed / success`                               | Baseline-seeded `plan-only` (`796046345802afa9d3821dc0db8fbee13b5a6cdd`): `gate` (19s) → `bootstrap-fleet` (21s) → `plan` (53s) → `record` (27s); `timings.json` (`plan_s: 74`, `runner_queue_s: 1612`, `build_s: 0`, `unclassified_jobs: []`, `sla_15min_met: true`); `deploy-records.json` seeded **23 units** (`1` ledger + `19` `workers-json` + `3` `github-releases`), dropping `no_baseline` **`61 → 39`**; 0 build runners; caught 4 unmapped `infra/fleet-converge/systemd/*` paths (fixed in PR `#29036`) |
| [`51222473291`](https://github.com/developing-today/code/actions/runs/51222473291) | `fleet-two-secret-proof` | `completed / success` (**`pass`**)                  | Clean-room two-secret proof (31s, artifact `fleet-two-secret-proof-51222473291-1`): `status: "pass"`, `ok: true`, `bws.secret_count: 290`, `op.ok: true`, `fleet_app.ok: true` (`order: "app:developing-today"`, `releases_read_ok: true`, `secrets_boundary_denied: true`, `user_endpoint_denied: true`). Closes [#28191](https://github.com/developing-today/code/issues/28191).                                                                                                                                  |
| [`51222902821`](https://github.com/developing-today/code/actions/runs/51222902821) | `tofu-cloudflare`        | `completed / success`                               | Full BWS-backed `import-check` (38s, artifact `tofu-cloudflare-import-production-51222902821`): `CLOUDFLARE_API_TOKEN` resolved via **`bws`**; **`Permission boundary: 31 granted, 0 denied, 0 not-found`**; `import-report.json`: `matched-import: 8` (`existing: 2`, `emitted: 6`), `declared-missing-live: 30`, `live-unmanaged: 239`, `ambiguous: 0`                                                                                                                                                            |
| [`51222482095`](https://github.com/developing-today/code/actions/runs/51222482095) | `fleet-delivery`         | `completed / success`                               | Two-secret `plan-only` (`50678fedf116fd956f1a3da5d4256f96f2ec9b43`): `gate` (23s) → `bootstrap-fleet` (21s) → `plan` (52s) → `record`; `fleet-bootstrap.json` **`credentials_mode: "two-secret"`**, **`unmapped_total: 0`**, **`unmapped_paths: []`**, `no_baseline: 39` (23 seeded), `build` & `promote` skipped (0 build runners); `timings.json`: `gate_s: 23`, `plan_s: 73`, `runner_queue_s: 1682`, `build_s: 0`, `unclassified_jobs: []`, `sla_15min_met: true`                                               |
| [`51291876387`](https://github.com/developing-today/code/actions/runs/51291876387) | `tofu-cloudflare`        | `completed / success`                               | Round 4 R2-backed `mode=plan` (`use_remote_backend=true`, bucket `fleet-tofu-state`, 6 committed `cloudflare_zone_setting` imports from PR `#29317`): verdict **`safe`** (`Create: 30, Update: 2 [importing: true], Replace: 0, Delete: 0, Forget: 0, No-op: 6`)                                                                                                                                                                                                                                                    |
| [`51291891108`](https://github.com/developing-today/code/actions/runs/51291891108) | `tofu-cloudflare`        | `completed / success`                               | Round 4 `mode=import-check` with live Workers drift check (PR `#29334` + PR `#29359`): **`live-workers-drift.json`**: **`live_total: 37, accounted: 37`** (`unit: 29, live_resource: 2, exclusion: 6`), **`unaccounted: 0, ok: true`**; `permission-boundary.json`: **`32 granted, 0 denied, 0 not_found`**; `import-report.json`: `matched-import: 8, existing: 8, emitted: 0, ambiguous: 0`. Closes [#28196](https://github.com/developing-today/code/issues/28196).                                              |
| [`51291904851`](https://github.com/developing-today/code/actions/runs/51291904851) | `fleet-delivery`         | `cancelled` (queue starvation after ~6h)            | Round 4 `mode=promote` (`environment=prerelease`, `units=mcpx`, `source_ref=main`): `gate` and `bootstrap-fleet` succeeded; `plan` cancelled during runner backlog. Re-dispatched as `51509242073`.                                                                                                                                                                                                                                                                                                                 |
| [`51291919066`](https://github.com/developing-today/code/actions/runs/51291919066) | `fleet-delivery-tests`   | `completed / success`                               | Round 4 remote **13/13** offline delivery suites green (including `fleet-delivery.live-workers-drift` from PR `#29334`)                                                                                                                                                                                                                                                                                                                                                                                             |
| [`51291932984`](https://github.com/developing-today/code/actions/runs/51291932984) | `workflow-lint`          | `completed / failure` (unrelated CORS test)         | Consolidated `main` audit after PRs `#29317`, `#29342`, `#29359`: `Validate workflows and composite actions`: **`success`**, `CI-policy agreement check (#7089)`: **`success`**, `every Rust source file is in its crate`: **`success`**, `main-broken automation contract tests`: **`success`** (only pre-existing unrelated CORS contract test failed)                                                                                                                                                            |
| [`51409548064`](https://github.com/developing-today/code/actions/runs/51409548064) | `fleet-delivery`         | `completed / success`                               | Post-Round-4 `plan-only` (`40cd2b2b35593407b31c84dd54360ec66ae9d9da`): `credentials_mode: "two-secret"`, `unmapped_total: 0`, `unmapped_paths: []`, **`no_baseline: 34`** (`39 → 34`), `unchanged: 9`, `runner_queue_s: 160`, `wall_s: 247`, `build_s: 0`, `unclassified_jobs: []`, `sla_15min_met: true`                                                                                                                                                                                                           |
| [`51509233861`](https://github.com/developing-today/code/actions/runs/51509233861) | `tofu-cloudflare`        | `queued` (Round 5 dispatch)                         | Live R2-backed `mode=apply` (`use_remote_backend=true`, `environment=production`) following green `safe` plan `51291876387` (`0` destroys, `0` replaces); includes post-apply `--require-empty` check                                                                                                                                                                                                                                                                                                               |
| [`51509242073`](https://github.com/developing-today/code/actions/runs/51509242073) | `fleet-delivery`         | `queued` (Round 5 dispatch)                         | Re-dispatched live `mode=promote` (`environment=prerelease`, `units=mcpx`, `source_ref=main`) exercising PR `#29342` Go `./cmd/<artifact_name>` build fix                                                                                                                                                                                                                                                                                                                                                           |

### Linked issues (#28185–#28200)

- **Closed (verified with evidence):**
  - [#28185](https://github.com/developing-today/code/issues/28185) Legacy tag grandfathering (PR #28249, run `50503806892`)
  - [#28186](https://github.com/developing-today/code/issues/28186) Unit map & planner (PR #28242, run `50499546673`)
  - [#28187](https://github.com/developing-today/code/issues/28187) Release ledger & serialization (PR #28249, run `50503806892`, live `refs/fleet/ledger`)
  - [#28188](https://github.com/developing-today/code/issues/28188) Delivery orchestrator workflow (PR #28228, PR #28277, run `50511286671`)
  - [#28189](https://github.com/developing-today/code/issues/28189) Event-driven coalesced wakeup + CI policy (PR #28228, auto-push run `50511397263`)
  - [#28190](https://github.com/developing-today/code/issues/28190) Delivery timing metrics (PR #28228, live `timings.json` from run `50511286671`)
  - [#28191](https://github.com/developing-today/code/issues/28191) Two-secret bootstrap live proof (PR #29195, green run `51222473291`: `status: "pass"`, `bws: 290`, `op: ok`, `fleet_app: ok`)
  - [#28193](https://github.com/developing-today/code/issues/28193) Workers family (a): shared-wrapper adapter (`delivery-worker-release.sh`, PR #28252)
  - [#28196](https://github.com/developing-today/code/issues/28196) Workers family (d): live Workers drift reconciliation (PR #29334, PR #29359, green run `51291891108`: `37` live, `37` accounted, `0` unaccounted; `32/32` permissions granted)
  - [#28200](https://github.com/developing-today/code/issues/28200) Delivery system docs & 62-unit checklist (PR #28251, PR #28259, PR #29016)
- **Open (10 closed, 6 open as of 2026-12-24T04:38Z):**
  - [#28192](https://github.com/developing-today/code/issues/28192) Binary-only unit cutovers — PR `#29342` fixes Go module `./cmd/<artifact_name>` build targets with `GOTOOLCHAIN=auto`; live `mcpx` prerelease run `51509242073` is queued (idempotent P7 retry follows)
  - [#28194](https://github.com/developing-today/code/issues/28194) Workers family (b): bespoke per-Worker workflow cutovers
  - [#28195](https://github.com/developing-today/code/issues/28195) Workers family (c): unregistered live Workers — PR `#29334` registered `id-mail` in `pm-stack/platform/workers.json` (with `WorkerBindingSpec.service: "mail"` binding override in `pm-stack/console/edge`); `#28195` `workers.json` assertion passes
  - [#28197](https://github.com/developing-today/code/issues/28197) Workers family (e): baseline `last-released` records — 5 verified baselines seeded in Round 4 (`pm-console-edge`, `decision-events`, `id-launchpad`, `bedside-and-away-backend` in PR `#29334`, plus `id-hosted-worker` = `b441ca0c9814b65da543ec8bd1c9c099f894c95d` in PR `#29393`); verified live in run `51409548064` (`no_baseline` **`39 → 34`**); `pm-service` synced in PR `#29345`
  - [#28198](https://github.com/developing-today/code/issues/28198) IaC live R2 state bucket + import + plan-empty apply — private R2 bucket `fleet-tofu-state` + `CLOUDFLARE_TFSTATE_BUCKET` active; PR `#29317` switched `infra/cloudflare/versions.tf` to `backend "s3" {}` and committed 6 `cloudflare_zone_setting` import blocks; R2-backed `mode=plan` run `51291876387` succeeded (**`safe`**, `Create: 30, Update: 2 [importing], Replace: 0, Delete: 0, No-op: 6`); live `mode=apply` run `51509233861` is queued
  - [#28199](https://github.com/developing-today/code/issues/28199) Laptop-hosted target pull convergence rollout — `scripts/laptop_converge.py` (PR #28252) and `infra/fleet-converge/` systemd timer + installer (PR #29008, mapped under `infra-systemd-sets` in PR #29036) merged; awaits host-side unit installation and `--apply` cutover
