# GitHub permissions and bootstrap secrets: what the Fleet App and the workflow `GITHUB_TOKEN` can and cannot do

**Kind:** point-in-time report (M0(b) of the Fleet release and infrastructure-as-code program, #25896 / #25899).
**Observed:** 2026-12-19 ~12:35–12:40 UTC against `developing-today/code` at `origin/main` = `5f5ee18475e1`.
**Method:** read-only GitHub API probes, repository source reading, and published GitHub Actions run history/logs. No release, tag, secret, variable, ruleset or environment was created, changed or deleted. Nothing was built or tested locally. No credential value was read or printed; Bitwarden and 1Password were never queried (no token for either exists in this sandbox).

> [!NOTE]
> The probes below ran as the sandbox's own identity (GitHub App user token of the _Antigravity for GitHub_ App,
> `X-Oauth-Client-Id: Iv23liuNmlOTgaZ5mkpZ`, acting as `dezren39`, repo `permissions.admin = true`).
> That identity is **neither** the Fleet App **nor** a workflow `GITHUB_TOKEN`. Where this report states what those two
> tokens can do, the source of each claim is labelled: **[declared]** (the App's public permission list),
> **[evidence]** (real runs, releases or commits in this repo), **[docs]** (documented GitHub semantics, not exercised here),
> or **[probe]** (an API call in this session). Anything unknowable from here is marked **UNKNOWN**.

## 1. Summary

| Question | Answer |
| --- | --- |
| Default `GITHUB_TOKEN` permission | `read` (`default_workflow_permissions: read`); repo setting `can_approve_pull_request_reviews: true` (Actions may open and approve PRs). |
| Can a job raise it? | Yes, per workflow/job `permissions:`; 50 of 158 workflow files already request some `write` scope and 38 request `contents: write`. Only 1 file has no top-level `permissions:` block. |
| `GITHUB_TOKEN` push to `main` | **Yes** with `contents: write`: no PR/review/status-check requirement exists on `main` **[probe]**; `cf-worker release: record atlas-search …` (`7ff3cc3851`) was authored and committed by `github-actions[bot]` **[evidence]**. Never force-push/delete (rulesets). Never a commit that touches `.github/workflows/**` (no `workflows` permission exists for `GITHUB_TOKEN`) **[docs]**, see #3118 in `auto-format.yml`. |
| `GITHUB_TOKEN` create tags and releases, upload assets | **Yes** with `contents: write`: `fleet-static-*` (2 assets) and `pm-console-android-v*` (3 assets) releases are authored by `github-actions[bot]` **[evidence]**. |
| Do `GITHUB_TOKEN`-made tags/releases trigger other workflows? | **No.** `release: published` runs exist for the 31 releases made by the Fleet App or by `dezren39`, and for **none** of the `github-actions[bot]` releases (`fleet-static-835ae76`: 0 runs; `pm-console-android-v21958568`: 0 runs) **[evidence]**. Matches GitHub's documented rule **[docs]**. |
| `workflow_dispatch` | Allowed with `actions: write` (documented exception to the no-recursion rule **[docs]**); no workflow in the repo does it today (`gh workflow run` appears only in a comment in `org-run.yml`). The Fleet App can (it has `actions: write`; one `workflow_dispatch` run was triggered by `developing-today-fleet[bot]`) **[evidence]**. |
| Cross-run artifact download (same repo) | **Yes** with `actions: read` and `actions/download-artifact` `run-id:` + `github-token: ${{ github.token }}`: used by `id-mail-worker-promote.yml` (`actions: read`, `contents: read`), `cold-store-rehydrator-promote.yml`, `muse-handoff-promote.yml`, `id-roc-game.yml` **[evidence]**. Cross-repo needs a PAT/App token **[docs]**. |
| Fleet App (id 5612056) | Repository permissions **[declared]**: `actions, checks, contents, issues, pull_requests, statuses, workflows` = write; `organization_projects` = write; `metadata` = read. **No** `administration`, `secrets`, `actions_variables`, `environments`, `deployments`, `packages`, `id-token`. Tokens it mints trigger downstream workflows **[evidence]** and may push workflow files. |
| Is the two-secret setup possible today? | **No.** Neither `BWS_ACCESS_TOKEN` nor `OP_SERVICE_ACCOUNT_TOKEN` exists as a repo secret. `BWS_ACCESS_TOKEN` is also not visible at org level (see §6). Operator action required: §9. |

## 2. Repository-level settings (probes)

All calls were `gh api <path>` (read, `GET`) unless noted. Status = HTTP status returned.

| Endpoint (`repos/developing-today/code/…` unless noted) | Status | Result |
| --- | --- | --- |
| `actions/permissions` | 200 | `{"enabled":true,"allowed_actions":"all","sha_pinning_required":false}` |
| `actions/permissions/workflow` | 200 | `{"default_workflow_permissions":"read","can_approve_pull_request_reviews":true}` |
| `actions/permissions/selected-actions` | 409 | "All actions and workflows are allowed on this repository" (no allow-list) |
| `actions/permissions/access` | 422 | "only applies to internal and private repositories" (repo is **public**, `visibility: public`) |
| `actions/oidc/customization/sub` | 200 | `{"use_default":true,"use_immutable_subject":false,"sub_claim_prefix":"repo:developing-today/code"}` |
| `immutable-releases` | 200 | `{"enabled":false,"enforced_by_owner":false}`: releases, their tags and assets stay mutable and deletable. |
| `rulesets` | 200 | Two active **branch** rulesets: `main: no deletions` (27431064, rule `deletion`) and `main: no force pushes` (27431063, rule `non_fast_forward`), both on `~DEFAULT_BRANCH`, bypass `OrganizationAdmin` and repository role id 5 (admin), `bypass_mode: always`. No **tag** ruleset exists. |
| `rules/branches/main` | 200 | active rule types: `deletion`, `non_fast_forward` (nothing else). |
| `branches/main/protection` | 200 | Classic protection present but empty: `required_status_checks.enforcement_level: off`, no required reviews, `enforce_admins: false`, `required_signatures: false`, `required_linear_history: false`, `allow_force_pushes: false`, `allow_deletions: false`, `block_creations: false`, `lock_branch: false`. |
| `tags/protection` | 404 | No legacy tag-protection rules (endpoint is also deprecated in favour of rulesets; the empty tag ruleset list is the authoritative answer). |
| `environments` | 200 | 10 environments (§5). |
| `actions/secrets` | 200 | 18 repo secrets, names only (§6). |
| `actions/variables` | 200 | 4 variables: `AUTO_FORMAT_LAST_SUCCESS_SHA`, `BRANCH_CLEANUP_LIVE`, `BWS_FRESHNESS_ENABLED`, `ID_LAUNCHPAD_GOOGLE_CLIENT_ID`. |
| `dependabot/secrets` | 403 | "Resource not accessible by integration" (probe identity lacks the scope; Dependabot secrets **UNKNOWN**). |
| `installation` | 401 | "A JSON web token could not be decoded" (this endpoint needs an App JWT, not an installation/user token). The Fleet App's installation permissions on this repo are therefore not directly readable from here. |
| `orgs/developing-today/actions/secrets`, `…/actions/permissions`, `…/actions/permissions/workflow`, `…/actions/variables`, `…/rulesets` | 403 each | "Resource not accessible by integration" (org-level secrets, defaults and rulesets **UNKNOWN** from API; see §6 for the run-log inference). |
| `apps/developing-today-fleet` | 200 | Public App record, see §3. (`apps/fleet` is 404: wrong slug.) |
| `repos/…` (repo object) | 200 | `allow_merge_commit: true`, `allow_squash_merge: true`, `allow_rebase_merge: false`, `allow_auto_merge: true`, `delete_branch_on_merge: true`; `secret_scanning` enabled, `push_protection` disabled. |

### Consequences for a release pipeline

- Any writer (a job with `contents: write`, or the App) can **fast-forward push `main`**. Nothing stops an unverified commit landing on `main`; the "protected main" guarantee in the program requirement must be enforced by the workflows (verify the SHA before promoting), not by branch protection. Recorded as a gap, not changed here.
- **Tags are unprotected and mutable**: a tag can be created, moved, or deleted by any `contents: write` token, and releases/assets can be edited or deleted (immutable releases are off). Tag **creation** is still atomic (`git push` of an existing tag name pointing at a different commit is rejected without `--force`), which is what the allocator design relies on; but nothing stops a rogue `--force` or delete. A tag ruleset (update/deletion blocked, bypass: the Fleet App) is a recommended hardening step (§9, item H4), not applied here.
- `can_approve_pull_request_reviews: true` means `GITHUB_TOKEN` with `pull-requests: write` can open and approve PRs; the repo has no required-reviews rule, so merge needs no approval anyway.

## 3. The Fleet GitHub App (id 5612056, "developing.today fleet")

### 3.1 Identity and permissions

`GET apps/developing-today-fleet` (200, public, no auth required) **[probe]**:

```text
id 5612056, slug developing-today-fleet, owner developing-today
permissions: actions write, checks write, contents write, issues write,
             metadata read, organization_projects write, pull_requests write,
             statuses write, workflows write
events: issues, issue_comment, pull_request, push
```

These are the App's _maximum_ permissions; the permissions actually granted on the `developing-today/code` installation cannot be read without an App JWT (`GET repos/…/installation` = 401). Behaviour in this repo **[evidence]** shows `contents`, `pull_requests`, `actions`/event delivery and releases work: `developing-today-fleet[bot]` authored 25 of the last 100 commits on `main`, authored releases `pm-console-android-v21797492`, `…v21799773` and all `id-launchpad-v*` releases, and triggered one `workflow_dispatch` run.

Two sibling Apps are in the same rotation with identical permission lists: _developing.today_ (id 5454422, owner developing-today) and _developing-today-backup_ (id 5562183, owner dezren39). Only the Fleet App is in scope of the program requirement.

### 3.2 How Fleet mints its token (sanctioned path)

Source: `pkgs/fleet/crates/fleet/src/gh.rs` (consts at lines 229-237, `mint_token` at ~1083), `doc/fleet/gh-credential-lifecycle.md`, `pkgs/fleet/docs/fleet-gh-credentials.md`.

1. `fleet gh <args…>` (or any `fleet` verb using the same provider) resolves **by name** through `fleet-secrets`: secrets broker first, then the `bws` CLI fallback (`BWS_ACCESS_TOKEN` env var when non-empty, else `~/.config/bitwarden/access-token` or `~/.config/bws/access-token`).
2. Fleet App credential names: private key = Bitwarden secret **`github-app.developing-today-fleet.private-key`** (PEM); App id = compiled-in constant `5612056` (override `FLEET_GH_APP_ID`).
3. In-process RS256 JWT (`iss`=5612056, `iat`=now−60 s, `exp`=now+540 s), signed by the system `openssl dgst -sha256 -sign` with the key on an inherited fd (never on disk or argv). So the runner needs `openssl` and, for the fallback leg, the `bws` binary.
4. `GET /app/installations` (paginated, 100/page) → match `account.login` to the owner (`developing-today` is the first default owner; others `developing-today-forks`, `dezren39`).
5. `POST /app/installations/<id>/access_tokens` with body `{}` (HTTP 201) → installation token, ~1 h TTL, exported as `GH_TOKEN` to the child `gh` only. **The body is empty, so the token carries the installation's full permission set on all of its repositories; Fleet does not down-scope.** (Follow-up idea: request `{"permissions":{"contents":"write"},"repositories":["code"]}` for release jobs.)

Rotation default (`fleet gh`): personal token first (`github-cli.hosts-yml`, Drew's OAuth token), then App legs (`app:` Fleet, `devtoday:`, `backup:`). **In CI, set `FLEET_GH_ORDER="app:developing-today"`** (grammar in the lifecycle doc) so the personal leg is never used and the Fleet App identity is deterministic; otherwise a CI run would silently use the owner's personal token.

The only credentials that are not obtainable through this chain are the ones that unlock the chain itself: `BWS_ACCESS_TOKEN` (Bitwarden Secrets Manager machine-account token) and, for 1Password-only names, `OP_SERVICE_ACCOUNT_TOKEN` (§7). The App's private key lives in Bitwarden, **not** in GitHub Actions secrets; this report did not read it (no Bitwarden token in this sandbox; reading it would require an operator-provided credential, which was not given).

### 3.3 What the Fleet App can and cannot do on this repo

| Operation | Fleet App installation token |
| --- | --- |
| Push to `main` | **Can** (fast-forward). **[evidence]** 25 commits on recent `main`; no ruleset applies a PR requirement. |
| Push workflow files (`.github/workflows/**`) | **Can** (`workflows: write`) **[declared]**. |
| Create tags / create releases / upload assets | **Can** (`contents: write`) **[evidence]** (`id-launchpad-v*`, `pm-console-android-v21797492`, `…v21799773`). |
| Trigger other workflows from the tag/release/push it creates | **Can** **[evidence]**: `mcpx-seed-collector` ran on `release: published` for `id-launchpad-v0.10.1` with `actor` = `developing-today-fleet[bot]`. Releases by the App therefore chain into `release`-triggered workflows. A tag **push** by the App likewise delivers `push` events **[docs]**, but no workflow currently has `on: push: tags` (all tag triggers are disabled per `.github/ci-policy.md`, "Tag-push triggers are disabled"). |
| `workflow_dispatch` another workflow | **Can** (`actions: write`) **[evidence]** (1 dispatch run attributed to the bot). |
| Download artifacts from another run (same repo) | **Can** (`actions: write` includes read) **[declared]**. |
| Read/write repo or environment **secrets**, repo **variables**, environments | **Cannot**: no `secrets`, `actions_variables`, `environments` permission **[declared]** (the repo's `AUTO_FORMAT_LAST_SUCCESS_SHA` variable write therefore uses a fine-grained PAT, `REPO_AUTOMATION_TOKEN`, instead). |
| Edit branch protection / rulesets / repo settings | **Cannot**: no `administration` **[declared]** (note: the _sandbox_ identity here can; the App cannot). |
| Publish packages (ghcr) / OIDC `id-token` | **Cannot** (no `packages`; `id-token` is a workflow-token-only permission) **[declared]**. |
| Bypass environment protection (required reviewers) | **Cannot** (Apps are not bypass actors; 3 environments require `dezren39`). |
| Bypass the `main` no-force-push/no-delete rulesets | **Cannot**: bypass actors are org admins and the admin role only. |
| Work across other orgs/repos | Only owners in the compiled-in lists (`developing-today`, `developing-today-forks`, `dezren39`); an unlisted owner is never minted dynamically. |

## 4. The workflow `GITHUB_TOKEN`

Default is `contents: read, metadata: read` plus whatever a workflow/job `permissions:` block lists. Real run evidence for the header: run 50487602091 (`bws freshness`) printed `GITHUB_TOKEN Permissions: Contents: read, Issues: write, Metadata: read` for the job that declares `contents: read` + `issues: write`.

| Operation | `GITHUB_TOKEN` | Notes |
| --- | --- | --- |
| Checkout, read API, download release assets | read (default) | Sufficient for normal downloads, as the requirement wants. |
| Push to `main` | **Can** with job `contents: write` | `record-worker-deploy.sh` uses the checkout's default credentials; retry-on-reject loop (`MAX_ATTEMPTS`, default 8) handles races. Authored/committed by `github-actions[bot]`, `unsigned`. Refused if the commit touches `.github/workflows/**`. |
| Push a **tag** | **Can** with `contents: write` | Tag push does **not** start workflows (§1). Existing-name tag at a different commit is rejected (atomic lock). Nothing prevents `--force`/delete (§2). |
| Create/edit/delete **releases**, upload **assets** | **Can** with `contents: write` | `gh release create/upload` in `publish-fleet.sh`, `pm-console-android.yml`. |
| Releases **published by `GITHUB_TOKEN` trigger** `on: release` workflows | **No** **[evidence]** | See §1; downstream collectors (`mcpx-seed-collector`) never ran for `fleet-static-*` or recent `pm-console-android-v*`. A chained step must use the Fleet App token, a PAT, or `workflow_dispatch`/`workflow_call`. |
| `workflow_dispatch` / `repository_dispatch` | **Can** `workflow_dispatch` with `actions: write` | The only event types `GITHUB_TOKEN` may start workflows with **[docs]**. Dispatch targets only workflows that define the trigger on the dispatched ref. |
| `workflow_call` | Same token and permissions as the caller | The callee can only **narrow** permissions; it inherits what the caller grants **[docs]**. |
| Cross-run **artifact** download | **Can** with `actions: read` | Same repo only; artifact retention applies (default 90 days; **UNKNOWN** if the repo/org overrides). Prefer GitHub Releases for anything that must outlive retention (also required by the program for binary units). |
| Create / approve PRs | **Can** with `pull-requests: write` | Allowed by repo setting; used by `flake-inputs-update` (PR #27786). |
| Merge PRs into `main` | **Can** with `pull-requests: write` + `contents: write` | No required reviews or checks. |
| Write repo **variables**, repo/env **secrets** | **Cannot** | No such permission key exists in the workflow `permissions:` vocabulary (stated in `auto-format.yml`). |
| Push `.github/workflows/**` | **Cannot** | No `workflows` permission for `GITHUB_TOKEN`. |
| Trigger anything from a push it made (except dispatch) | **Cannot** | Documented recursion guard. |
| Read secrets of an `environment:` job | Only after the environment's protection passes | 3 environments need `dezren39` approval; 6 are restricted to `main`/a custom branch policy (§5). |
| Anything outside this repository | **Cannot** | Token is scoped to the running repo. |

Workflows from forks and `pull_request` events receive **no** secrets; the repo has no PR-triggered builds anyway (`ci-policy.md`, 2026-11-13 ruling).

### What stays inside the "don't broaden the default token" rule

The default remains `read` (repo setting untouched). Everything above that needs write is **per-job**: `contents: write` only on the job that pushes the record commit / creates the release (the pattern already used by 38 workflows, for example `fleet-static-release.yml` has workflow-level `contents: write`), `actions: read` only on the job that downloads artifacts, `actions: write` only on the job that dispatches. Operations the `GITHUB_TOKEN` fundamentally cannot do (§4 "Cannot" rows, plus "release must trigger another workflow") are exactly the ones that need the Fleet App token (§3), obtained through Fleet from the Bitwarden key, not a new Actions secret.

## 5. Environments

`GET environments` (200) lists 10. Environment **secrets and variables could not be listed** (403 "Resource not accessible by integration" on `environments/<name>/secrets` and `/variables` for every environment). Their existence/names are therefore **UNKNOWN** from here, including whether an environment-scoped `BWS_ACCESS_TOKEN` or `OP_SERVICE_ACCOUNT_TOKEN` exists (no workflow references `OP_SERVICE_ACCOUNT_TOKEN`; the one reference to `secrets.BWS_ACCESS_TOKEN` is in a job without `environment:`, so an environment-scoped value could not have reached it).

| Environment | Admin bypass | Protection | Deployment branch policy (`GET …/deployment-branch-policies`) |
| --- | --- | --- | --- |
| `atlas-search-production` | yes | branch policy | custom: `main` |
| `cloudflare-smoke-bootstrap` | no | **required reviewer** + branch policy | custom: `main` |
| `cloudflare-smoke-upload` | no | **required reviewer** + branch policy | custom: `main` |
| `github-ci-cloudflare-upload` | no | **required reviewer** + branch policy | custom: `main` |
| `github-pages` | yes | branch policy | custom: `main` |
| `pkarr-worker-auto-production` | yes | branch policy | custom: `main` |
| `pm-console-android` | yes | branch policy | custom: `main` |
| `copilot` | yes | none | **none: any ref may use it** |
| `desktop-commander-production` | yes | none | **none: any ref may use it** (404 on policies) |
| `mcpx-production` | yes | none | **none: any ref may use it** (404 on policies) |

Reviewer for the three gated environments is `dezren39` (`prevent_self_review: false`). A job targeting those environments **waits for a human approval**, which is incompatible with an unattended 15-minute delivery path; the program must either keep such units on a manual approval step explicitly, or move their credentials into a `main`-only, reviewer-free environment (a hands item, §9 H5). Three environments (`copilot`, `desktop-commander-production`, `mcpx-production`) have no branch restriction: a manual dispatch from any ref can use their secrets, which is a pre-existing gap for the "another ref must not quietly promote to production" requirement.

## 6. Repo secrets and the two bootstrap secrets

### 6.1 State (repo level, `GET actions/secrets`, 200, names only)

`BACKUP_APP_PRIVATE_KEY, BACKUP_WEBHOOK_SECRET, BACKUP_WORKER_BEARER, CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_API_TOKEN, CLOUDFLARE_CONTAINERS_TOKEN, PMCF_BRIDGE_TOKEN, PMCF_BROKER_ACCESS_ID, PMCF_BROKER_ACCESS_SECRET, PMCF_CLOUDFLARE_TOKEN, PMCF_GITHUB_TOKEN, PMCF_OWNER_EMAIL, PMCF_QUEUE_TOKEN, R2_ACCESS_KEY_ID, R2_REHOST_ACCESS_KEY_ID, R2_REHOST_SECRET_ACCESS_KEY, R2_SECRET_ACCESS_KEY, REPO_AUTOMATION_TOKEN` (18).

| Secret | Repo-level | Org-level | Environment-level |
| --- | --- | --- | --- |
| `BWS_ACCESS_TOKEN` | **absent** | Not listable (403). **Inferred absent/not-visible to this repo**: in run 50487602091 (workflow `bws freshness`, job `live check`, job without `environment:`) the step env printed `BWS_ACCESS_TOKEN: ` empty; an org or repo secret visible to this repo would render `***`. | **UNKNOWN** (403) |
| `OP_SERVICE_ACCOUNT_TOKEN` | **absent** | **UNKNOWN** (403; no workflow reads it, so no run can corroborate) | **UNKNOWN** (403) |

The `workflows` reference 69 distinct `secrets.*` names (survey_3), of which about 45 are not repo-level (Cloudflare per-Worker tokens, Turso, PMCF app credentials, Android keystore, …). By elimination they are environment-scoped, org-scoped, or simply unset; this report did not attempt to classify them one by one. `BWS_ACCESS_TOKEN` is the only Bitwarden-related name referenced, in `.github/workflows/bws-freshness.yml:68` (runs on the self-hosted `amd-laptop-bws` runner, which also keeps its own local BWS token; the empty value above shows the secret is not what it uses).

### 6.2 Related existing credentials (not a substitute)

`REPO_AUTOMATION_TOKEN` is a fine-grained PAT (`developing-today-code-automation`, this repo only; used by `auto-format.yml`, `org-run.yml`, `pm-turso-admin.yml` for pushes that must trigger downstream workflows, workflow-file pushes and variable writes). It is an additional secret already present, not a second Fleet App path; the program requirement says not to silently add secrets, so the release path must not depend on it (it may remain for its existing consumers). `BACKUP_APP_PRIVATE_KEY` is the key of the _backup_ App (id 5562183), used with `actions/create-github-app-token` in `github-backup-hosted-publisher.yml`; it is not the Fleet App key.

### 6.3 How Fleet and `bootstrap.sh` expect the two secrets

| Item | Bitwarden (`BWS_ACCESS_TOKEN`) | 1Password (`OP_SERVICE_ACCOUNT_TOKEN`) |
| --- | --- | --- |
| What it is | Bitwarden Secrets Manager **machine-account access token** (`bws`) | 1Password **service-account token** (`op`) |
| Env var | `BWS_ACCESS_TOKEN` | `OP_SERVICE_ACCOUNT_TOKEN` |
| On-disk fallback (non-interactive Fleet callers) | `~/.config/bitwarden/access-token`, then `~/.config/bws/access-token` (`fleet-secrets/src/lib.rs` `bws_token_from`) | `~/.config/op/service-account-token`, then `~/.config/1password/service-account-token` (`op.rs` `op_token_from`) |
| `scripts/muse/bootstrap.sh` | Phase `token`: reads `BWS_ACCESS_TOKEN` (env, hidden prompt, or stdin), strips whitespace, stores mode 600, then verifies with `bws secret list -o json`; dies with "bws cannot list secrets with the token" if the token cannot list. This token is the only secret a person hands over. | Optional in `bootstrap.sh`: if `OP_SERVICE_ACCOUNT_TOKEN` is set it is stored mode 600; later `check` uses `op whoami` when present. |
| Fleet client chain | Broker (`GET /secret/<name>`) first, then `bws secret list` + `get` by key name. **A hosted runner has no broker, so only the `bws` leg exists there**; the `bws` fallback does **not** filter by project (it matches on `key` across everything the token can see) | `OpSource` is a **client-chain-only** source; the broker never serves 1Password names. Fleet never fetches this token from a vault; the operator provides it once. |
| Scope to grant | Read-only machine account whose projects contain every secret name the deploy chain resolves (at minimum `github-app.developing-today-fleet.private-key`, and the per-unit deployment credential names: Cloudflare, R2, Turso, signing keys). Write is not needed by the release path (writes use `BwsStore` with `[secrets] bws_project_id` / `FLEET_BWS_PROJECT_ID`). | Read-only service account on the vault(s) named by `[secrets] op_vault` / `FLEET_OP_VAULT` (the 1Password mirror of the BWS project, per the dual-write `fleet secrets put` design, #13948). |
| Used in CI today | **Not at all** on GitHub-hosted runners. `bws-freshness.yml` is the only workflow reading it (self-hosted laptop runner). | Not referenced by any workflow. |

`bootstrap.sh` itself downloads a pinned Fleet (`FLEET_URL`/`FLEET_SHA256` = `fleet-static-dcfb358`, `32791b06080d9e5592c64e01b9e04b29a59231143cbbe78cd75f7b1fad091ad4`) from this repo's own release over anonymous HTTPS; that download needs **no** GitHub credential (public repo, public release assets). The CI workflow would pass the two Actions secrets as the env vars above and let `fleet gh` mint the App token.

Clean-room statement for the program's two-secret proof: with only these two repo secrets present, a hosted runner can (a) download the pinned Fleet with no token, (b) resolve `github-app.developing-today-fleet.private-key` via `bws`, (c) mint the Fleet App installation token in-process, and (d) use that token for release/tag/dispatch operations the default `GITHUB_TOKEN` cannot perform. Whether the machine account actually contains the required names, and whether `openssl` and `bws` are present on the runner image, were **not** verified here (no credentials).

## 7. Boundaries and how each is solved without broadening the default token

| Operation needed by the program | `GITHUB_TOKEN` (job-scoped) | Fleet App token | Chosen approach |
| --- | --- | --- | --- |
| Download inputs, artifacts of the same run | read (default) | n/a | Default token. |
| Download a prior run's artifact | `actions: read` | n/a | Job-scoped `actions: read`. |
| Push the verified-SHA record commit | `contents: write` | yes | Job-scoped `contents: write` with the existing race-safe loop; use the App token if the commit must trigger CI. |
| Create the tag at the verified SHA + create release + upload assets | `contents: write` works | works | Either; but **if any workflow must react to that release/tag** use the App token. |
| Start a follow-on workflow from the release/tag | **No** | **Yes** | App token (or explicit `workflow_dispatch`/`workflow_call` by the orchestrator, which is preferred: no event-chaining). |
| Touch `.github/workflows/**` | No | Yes | App token. |
| Write repo variables / secrets | No | No (no permission) | Not needed; keep state in tags, releases, version files, and the orchestrator's own artifacts. `REPO_AUTOMATION_TOKEN` stays only for existing consumers. |
| Production promotion from a non-`main` ref | n/a | n/a | Enforce in the reusable workflow (promote only when the resolved SHA equals protected-`main` head and verification evidence exists). Branch protection cannot do it (§2). |

## 8. Reproduction (read-only commands; outputs are those summarised above)

```bash
R=developing-today/code
gh api repos/$R/actions/permissions                      # 200 enabled, allowed_actions all
gh api repos/$R/actions/permissions/workflow             # 200 read, can_approve true
gh api repos/$R/rulesets                                 # 200 two branch rulesets
gh api repos/$R/rulesets/27431064; gh api repos/$R/rulesets/27431063
gh api repos/$R/branches/main/protection                 # 200 empty protection
gh api repos/$R/tags/protection                          # 404
gh api repos/$R/environments                             # 200, 10 environments
gh api repos/$R/environments/<name>/secrets              # 403 for all
gh api repos/$R/actions/secrets --jq '.secrets[].name'   # 18 names, no BWS/OP
gh api orgs/developing-today/actions/secrets             # 403
gh api repos/$R/installation                             # 401 (needs App JWT)
gh api apps/developing-today-fleet --jq '{id,permissions}'  # 200, id 5612056
gh api "repos/$R/actions/runs?event=release&per_page=100" --paginate \
  --jq '.workflow_runs[]|[.head_branch,.triggering_actor.login]|@tsv' | sort | uniq -c
gh api "repos/$R/releases?per_page=100" --jq '.[]|[.tag_name,.author.login,(.assets|length)]|@tsv'
gh run view 50487602091 -R $R --log | grep -E 'GITHUB_TOKEN Permissions|BWS_ACCESS_TOKEN'
```

## 9. Hands items (only a person can do these)

- **H1: create repo secret `BWS_ACCESS_TOKEN`** on `developing-today/code`. Value: a Bitwarden Secrets Manager **machine-account** access token, read-only, with access to every project containing the names Fleet resolves for deploys (minimum `github-app.developing-today-fleet.private-key`; then the per-unit Cloudflare/R2/Turso/signing names the unit map lists). Command: `gh secret set BWS_ACCESS_TOKEN -R developing-today/code` (paste on stdin, never argv). Verify: `gh secret list -R developing-today/code | grep BWS_ACCESS_TOKEN`.
- **H2: create repo secret `OP_SERVICE_ACCOUNT_TOKEN`**: a 1Password **service-account** token, read-only on the vault named by `FLEET_OP_VAULT`/`[secrets] op_vault` (the mirror of the BWS project). `gh secret set OP_SERVICE_ACCOUNT_TOKEN -R developing-today/code`.
- **H3: confirm the Fleet App installation grants what §3 assumes** on `developing-today/code`: Settings → GitHub Apps → "developing.today fleet" → Configure: `contents`, `actions`, `pull_requests`, `workflows` write, repository access includes `code`. The sandbox cannot read the installation (401). Also confirm the private key in Bitwarden is the **current** key for App 5612056 (not revoked) (`github-app.developing-today-fleet.private-key`).
- **H4 (recommended hardening, not blocking):** add a **tag ruleset** (`refs/tags/*`: block update and deletion, bypass the Fleet App) and consider turning on **immutable releases**; today any `contents: write` token can move or delete release tags. Requires repo-admin; not applied by this PR.
- **H5 (only if those units must deploy unattended):** the three reviewer-gated environments (`cloudflare-smoke-bootstrap`, `cloudflare-smoke-upload`, `github-ci-cloudflare-upload`) block on `dezren39`'s approval; add a `main`-restricted, reviewer-free environment or accept manual approval for those units. And add a `main` branch policy to `copilot`, `desktop-commander-production`, `mcpx-production`.
- **H6 (to remove the remaining UNKNOWNs):** an org owner can run `gh secret list --org developing-today` and `gh api repos/developing-today/code/environments/<name>/secrets` once to confirm there is no org-level or environment-level `BWS_ACCESS_TOKEN` / `OP_SERVICE_ACCOUNT_TOKEN` (this sandbox token gets 403).

## 10. Caveats

- Not exercised live: a Fleet-App-minted token and a real `GITHUB_TOKEN` write (no credentials for the former; the latter requires dispatching a workflow, out of scope for this doc-only task). The CAN/CANNOT split for `GITHUB_TOKEN` is therefore taken from this repo's own history (releases, record commits, release-event run attribution) plus documented GitHub semantics, both labelled in the tables.
- The App's _installation_ permissions on this repo may be narrower than its published maximum (401 on the installation endpoint).
- Counts (workflow files, referenced secrets) are snapshots of `5f5ee18475e1` and drift.
- The repo history shows `fleet-static-release` has failed on its last scheduled runs (the M0(a) fix is tracked separately); that does not change any permission conclusion above.
