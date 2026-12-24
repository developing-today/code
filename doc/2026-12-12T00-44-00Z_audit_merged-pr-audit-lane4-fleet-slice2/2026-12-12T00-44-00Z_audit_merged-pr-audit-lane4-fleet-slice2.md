# AUDIT-7 Lane 4 — `dezren39/fleet` merged-PR audit, slice 2

- **Date:** 2026-12-12 (UTC)
- **Queue task:** `developing-today/code#28228` (lane `code-g`)
- **Tracking issue:** [code#13879](https://github.com/developing-today/code/issues/13879)
- **Umbrella:** [code#13871](https://github.com/developing-today/code/issues/13871)
- **Repository audited:** [`dezren39/fleet`](https://github.com/dezren39/fleet)
- **Census source:** exact PR set in task 28228, produced by set subtraction against earlier Lane 4 packets from the merged-PR census checked through `2026-12-11T23:58:12Z` at code main `be4985d6dd928891828083b64a484d5b963d2523`.
- **Public ledger:** canonical [code#13879 comment 7641548138](https://github.com/developing-today/code/issues/13879#issuecomment-7641548138). The same 26-row ledger was accidentally posted a second time as [comment 7641818597](https://github.com/developing-today/code/issues/13879#issuecomment-7641818597); both were read back, each has the exact 26-row set, and the first is the canonical reference. No further ledger comment was posted. Both posts used the sanctioned `gh-post` helper's developing.today GitHub App leg.

## Brief (verbatim)

> AUDIT-7 Lane 4 (MERGED-PR-AUDIT) follow-on. Audit each PR number in this packet one by one: read the full PR body and file patch, identify the spawning issue (especially Closes/Fixes), read the issue and comments, check later merged PRs before filing, apply exactly one Lane 4 outcome label, and post a per-PR ledger on code#13879. Use fleet gh for reads and the documented GitHub App write path; do not reopen issues (Lane 2 owns closure corrections). Do not redo earlier batch audits.
>
> Repository: dezren39/fleet
>
> Tracking issue: https://github.com/developing-today/code/issues/13879
>
> Checked through: 2026-12-11T23:58:12Z
>
> Exact PR numbers are in payload.slice.pr_numbers (26 IDs).

## Method and verification

- Audited only the exact packet IDs: **#1, #114–#117, #120–#121, #123, #125–#126, #129, #131–#132, #134–#143, #145–#146, #148** (26 unique PRs).
- GitHub reads used `fleet gh api` only. Four independent read-only batches captured each full PR object/body, complete file list/patch, conversation and review-comment sets, linked spawning issue/comment records with comment counts, and relevant later-merged PR evidence.
- PR changed-file counts and conversation-comment counts were checked against API metadata. Linked issue comment counts were checked against issue metadata; issues referenced only as later completion evidence were retained in raw captures.
- Existing `audit:*` labels were absent on these packet PRs. The label set already existed in `dezren39/fleet`; exactly one verdict label was applied per PR via the Fleet GitHub API and read back. The final readback snapshot is in `supplements/label-readbacks/`.
- The canonical #13879 ledger was posted by the `gh-post` GitHub App leg after its pre-post scan and read back via `fleet gh api`. A duplicate post was made accidentally; both readbacks are preserved as `supplements/tracking/ledger-comment-7641548138.json` and `supplements/tracking/ledger-comment-7641818597.json`.
- No issue was reopened or closed, and no new gap/bug issue was filed. The partial remainder for #126 is already tracked by the still-open fleet#88; no duplicate was created.

## Parallel evidence batches

The read-only workers wrote disjoint raw captures and summaries on their own pushed branches; this record branch merged those commits:

- Batch A, PRs #1/#114–#117/#120–#121 — `code-g/28228-audit-a` @ `c198fea60c0507fde305a323e198db556ef92f68`.
- Batch B, PRs #123/#125–#126/#129/#131–#132 — `code-g/28228-audit-b` @ `34b14ed325f22252bbff5bf3ab215bb189d27aeb`.
- Batch C, PRs #134–#139 — `code-g/28228-audit-c` @ `809ab0f2b3bd54a517006ec11fc93db21d43b8ca`.
- Batch D, PRs #140–#143/#145–#146/#148 — `code-g/28228-audit-d` @ `7c914c2dc8a54301c27967caa97c586d8d8952c1`.
- Tracker #13879 and umbrella #13871 were read live before acting. The active Lane 4 claims found there cover other repositories/slices, not these `dezren39/fleet` PR IDs.

## Results

| Outcome                 |  Count |
| ----------------------- | -----: |
| `audit:complete`        |      9 |
| `audit:no-issue`        |     10 |
| `audit:completed-later` |      5 |
| `audit:partial`         |      2 |
| `audit:gap-filed`       |      0 |
| `audit:bug-filed`       |      0 |
| **Total**               | **26** |

## Per-PR ledger

|   PR | Spawning issue / relation | Verdict / label         | Finding                                                                                                                                                                                                                                                                                                 |
| ---: | ------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
|   #1 | None identified           | `audit:no-issue`        | Renovate setup/configuration change; body and available conversation have no spawning or closing issue.                                                                                                                                                                                                 |
| #114 | code#13774                | `audit:completed-later` | Bootstrap-fetch slice; later #115–#117 address auth/phase failures, and code#14558 records the broader end-to-end acceptance complete.                                                                                                                                                                  |
| #115 | code#13774                | `audit:completed-later` | Checkout-token bootstrap slice; subsequent #116/#117 and later code#14558 complete the source issue's broader acceptance.                                                                                                                                                                               |
| #116 | code#13774                | `audit:completed-later` | Replaces placeholder token expressions; subsequent #117 and later code#14558 complete the broader issue.                                                                                                                                                                                                |
| #117 | code#13774                | `audit:completed-later` | Scopes bootstrap phases; later code#14558 records the remaining one-shot/end-to-end issue acceptance.                                                                                                                                                                                                   |
| #120 | fleet#111                 | `audit:complete`        | Restored build-script units are swept from the Cargo target cache with a focused regression test; issue evidence records successful verification. Later #121/#125/#129 touch the prep script for distinct issues and do not undo this behavior.                                                         |
| #121 | fleet#119                 | `audit:complete`        | Reconciles the executor with target-repository `rust-toolchain.toml` pins and tests; issue comments record the acceptance proof. Later #125/#129 address distinct fallback/skip-pattern behavior.                                                                                                       |
| #123 | fleet#122                 | `audit:complete`        | Preserves command logs/artifacts for cancellation and failure paths with a wiring test, as requested by the source issue. Later #141 changes artifact action versions, not this behavior.                                                                                                               |
| #125 | fleet#124                 | `audit:complete`        | Adds the pin-less-target default-toolchain fallback and two fixtures; source issue's scoped acceptance is evidenced. Later #129 changes the separate prep-skip predicate.                                                                                                                               |
| #126 | fleet#88                  | `audit:partial`         | The cache-export leg is fixed, but the same proof run still fails the subsequent org-package push due to missing GHCR write scope. That end-to-end build-leg remainder is already tracked on open #88. Later workflow action/runner bumps do not resolve it.                                            |
| #129 | code#13634                | `audit:complete`        | Honors `FLEET_PREP_SKIP` patterns and includes a regression test; the source issue's fix and verification are recorded.                                                                                                                                                                                 |
| #131 | None identified           | `audit:no-issue`        | Renovate `actions/cache` v4→v6 update; upstream release-note references are not fleet issue links. No later merged replacement/correction was found.                                                                                                                                                    |
| #132 | None identified           | `audit:no-issue`        | Renovate `actions/checkout` v4→v7 update; upstream release-note references are not fleet issue links. No later merged replacement/correction was found.                                                                                                                                                 |
| #134 | None identified           | `audit:no-issue`        | Renovate `actions/create-github-app-token` v2→v3 pin update; no spawning/closing issue. Later workflow edits are unrelated.                                                                                                                                                                             |
| #135 | None identified           | `audit:no-issue`        | Renovate macOS 15→26 runner update; no spawning/closing issue. Later fleet-command edits do not change this runner selection.                                                                                                                                                                           |
| #136 | None identified           | `audit:no-issue`        | Renovate Ubuntu 24.04→26.04 runner substitutions across nine workflows; no spawning/closing issue. Later action-version changes are unrelated.                                                                                                                                                          |
| #137 | None identified           | `audit:no-issue`        | Renovate `docker/build-push-action` v6→v7 pin update; no spawning/closing issue. Later workflow edits change other actions.                                                                                                                                                                             |
| #138 | code#16626                | `audit:complete`        | Classifies failed forks via compare API and adds regression coverage; issue comments record the later fleet#12 mirror follow-up and the acceptance completion.                                                                                                                                          |
| #139 | None identified           | `audit:no-issue`        | Renovate `docker/login-action` v3→v4 update; no spawning/closing issue. Its sole PR comment says it was under a verify-only hold, but the PR is recorded merged and no release of that hold appears in the comment stream. This process discrepancy is recorded, not turned into an implementation gap. |
| #140 | None identified           | `audit:no-issue`        | Renovate `docker/setup-buildx-action` v3→v4 pin update; no spawning/closing issue.                                                                                                                                                                                                                      |
| #141 | None identified           | `audit:no-issue`        | Renovate artifact action major-version updates; no spawning/closing issue. Later action updates do not supersede the versions changed here.                                                                                                                                                             |
| #142 | code#16819                | `audit:complete`        | Adds `bun.lock`/`bun.lockb` to dependency hashing and removes the OS-wide restore fallback, matching the source issue's cache-key requirements.                                                                                                                                                         |
| #143 | fleet#128                 | `audit:completed-later` | Adds T1 bearer provisioning inside dispatched jobs; later #145 installs the pinned Fleet binary needed by the end-to-end call, and #148 advances that pin. The source issue #128 subsequently records the complete end-to-end proof.                                                                    |
| #145 | fleet#144                 | `audit:complete`        | Installs the pinned Fleet binary in tier dispatch jobs with checksum verification, matching the issue's missing-binary failure scope.                                                                                                                                                                   |
| #146 | code#18165                | `audit:partial`         | Adds the source-scoped Renovate exclusion for passive mirrors. The source issue remains open for a successful publisher/probe cycle; that remainder is already tracked by fleet#26861.                                                                                                                  |
| #148 | fleet#147                 | `audit:complete`        | Updates the pinned Fleet release and test expectation to `fleet-static-226d38c`; source issue comments record the config/deployed-binary verification. It also provides later completion evidence for #128/#143.                                                                                        |

## Label readback and follow-ups

- The ledger row set equals the packet set exactly: 26 rows, 26 unique IDs, no missing, extra, or duplicate PR numbers.
- The Fleet API readback has exactly one current `audit:*` label on each PR, matching the verdict above.
- Existing follow-ups: #88 for the incomplete GHCR build leg under #126; fleet#26861 for the publisher/probe-cycle remainder under #146; code#14558 and fleet#12 are later completion evidence for the earlier bootstrap/mirror slices.
- No new gap/bug issues were filed, and no issue closure correction was performed (Lane 2 owns that work).

## Supplements

- `supplements/packet-census.json` — exact task packet IDs and source census metadata.
- `supplements/batch-a/{raw.json,ledger.md}` — full evidence for #1, #114–#117, #120–#121.
- `supplements/batch-b/{raw.json,ledger.md}` — full evidence for #123, #125–#126, #129, #131–#132.
- `supplements/batch-c/{raw.json,ledger.md}` — full evidence for #134–#139.
- `supplements/batch-d/{raw.json,ledger.md}` — full evidence for #140–#143, #145–#146, #148.
- `supplements/tracking/` — fresh tracker/umbrella issue bodies and paginated comment captures, read before the audit.
- `supplements/label-readbacks/` — post-write Fleet API label snapshots for every packet PR.
