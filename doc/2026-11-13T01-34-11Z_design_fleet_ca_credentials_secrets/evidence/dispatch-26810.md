# Dispatch-26810 — scoped #9159 Summit continuation

- Date: 2026-12-02. Owner: `ses_e5dc99e36b5ffeAfiSNHdNBAtm` on the deliberately
  requested Summit route; parent logistics session `ses_e5dc9a0612bffeFM9QJVwP7b2B`.
- Worktree: `/home/user/git/fleet/dispatch-code-26810` only; preserved branch
  `design/fleet-ca-v03-buildout`, existing draft PR
  <https://github.com/developing-today/code/pull/9245>.
- Start head: `51460d5c345ac74ef481707b1d0654b06ad1f2db`; preflight clean.
  `.fleet-session-id` is pre-existing harness state and is not staged.
- Explicit current user authority removes the old assignment/incorrect small-fix
  parking boundary. This is design/l continuation, not a scheduled small_fix.
- Read fresh: #9159/#9155 bodies/comments, #9245 metadata; no native #9159 children
  before this run. #9155 2026-11-23 confirms reversible working defaults and says
  implementation does not depend on merging all of unfinished #9245.
- Narrow safety: no production CA, vault access/writes/exports (even test material),
  rotation, credentials, DNS/trust, deployment, actual schedules or live reconciliation.

## Additive deliverables

- `designs/reconciliation-acceptance-2026-12-02.md`: 13 source-condition rows,
  38 lifecycle edges, 22 failure-injection requirements, 12 replay proof obligations,
  encrypted-journal/schema/partition contract, isolated restore and chosen defaults.
- `designs/reconciliation-event-v1.schema.json`: proposed closed decrypted-event
  schema, not deployed storage or a secrecy/provenance proof by itself.
- `experiments/reconciliation_contract.py`: finite metadata-only model/checker.
- `planning/plans/fleet-reconciliation-9159.md`: 11 slices / 6 waves; 10 crucial,
  1 recommended; 5-way peak parallelism. Splits REC-01/05/07 to avoid L-size PRs;
  reuses #17142 for multi-source cadence rather than duplicating a laptop timer.

Old reviewed design/proposal files and all global inventory/mapping/manifest/ruling
files stay unchanged. Current-main witness `c5e3f22a1e68d94940cc3df5e8782851d1730766`
shows name-only SecretStore and delete/recreate BWS put are not safe native-ID update
ports. The plan establishes canonical #9158 shared types/ports, no parallel model,
and refuses implicit reuse of dual_put/value_anchor as protected reconciliation.

## Independent reads / review

- `ses_e5dc99d8651ffeErkTYELaIWEo` (Summit, read-only): mapped existing design,
  source matrix and exact prior review hashes; all four old review hashes match.
  Identified full matrix, one-sided history, encrypted-journal and restore precision
  gaps, incorporated here. Old traceability partial/unresolved rows are not silently
  relabelled expert-reviewed.
- `ses_e5dc99d687dffeAjAUuUrMsKRW` (Summit, read-only): fresh native-child/all-state
  dedup, adjacent #13948/#17142/#17143 and current-main ports/queue schema checks.
  No duplicate granular REC implementation issue found; #17143 is shipped prior art,
  #17142 owns runner/init/cadence. `feature_slice` is supported by current queue;
  stale local four-kind schema is not used as authority.
- `ses_e5dc993141affetXp4HrbjWZ9Z` (Summit, independent read-only reviewer):
  first pass found graph reachability, unsafe negative-lookup retry assumptions,
  missing dependency-file ownership, pre-plan digest ambiguity and tautological
  experiment sections. All fixed; fresh final read returned **no concrete must-fixes**
  and independently ran 864/256/24/198/85 model checks plus 11-step/6-wave checker.
- `ses_e5dc98d0053ffeEixZbazRAmyT` (Summit, cold handoff reader): all eleven
  issue drafts content-ready, no blocking questions. Advisories incorporated:
  step-1 public event types, withheld history-authorization token on partial mirror,
  injected initial-backup proof (no reverse edge to recovery), anchored-mode wording,
  and red→green receipts in each worker's own PR.

## Executed local verification (not implementation proof)

- `python3 -I .agents/skills/feature-plan/scripts/plan_check.py planning/plans/fleet-reconciliation-9159.md`
  → `ok: 11 steps in 6 waves`.
- `python3 -I doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/experiments/reconciliation_contract.py --check`
  → 864 merge/clock cases, 256 visibility cases, 24 finite reducer/retry/history
  cases, 198 duplicate projection deliveries, 85 artifact IDs; all assertions pass.
- Strict parser negative checks: unknown flag, stray positional, `--check=yes`,
  and missing required `--check` each exit 2 before artifact reads/work.
- These are a finite model, allowlist shape checks and artifact-ID checks only;
  **not** full JSON Schema validation, Rust execution, authenticated encryption,
  real crash/fsync recovery, adapter guard tests, backup restoration or production
  readiness. FI01–22 and P01–12 remain future implementation acceptance.

## Publication receipts

Pending review and numeric/native-parent/queue readback in this same dispatch.
No final 157-proposal/global enriched manifest is emitted or approved.

## Remaining programme scope

#9159 and #9155 stay OPEN; #9245 stays draft, unmerged. Historical global outstanding
704 unresolved +120 partial source outcomes, member gaps, ADD-A-023 pending expert
status and final manifest approval are not resolved by this scoped pass. Exact
current global counts are not recomputed here. Other domains/full audit remain
#9156/#9155 work; no false whole-program completion claim.

Start progress: <https://github.com/developing-today/code/issues/9159#issuecomment-7343139429>.
