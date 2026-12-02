# Fleet reconciliation — scoped implementation plan for #9159

- Status: draft
- Roadmap item: [Fleet CA F3/F4](../../doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/implementation-roadmap.md#additive-implementation-frontiers)
- Design: [acceptance contract](../../doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/designs/reconciliation-acceptance-2026-12-02.md), complementing the unchanged reviewed reconciliation design.
- Issues: #9159 (existing domain owner/orchestration), #18358 (dispatch-26810); numeric step receipts in the delivery table below.
- Package: Fleet v0.3 design mill; scoped REC-01…08 publication, not a final programme manifest.
- Planned against: preserved draft head `51460d5c345ac74ef481707b1d0654b06ad1f2db`; current-main integration witness `c5e3f22a1e68d94940cc3df5e8782851d1730766` (2026-12-02).

## Goal

Deliver a deterministic, fieldwise, history-first reconciliation library with fake
provider/fault seams, append-only encrypted-journal contract, restartable item
checkpoints, false-delete prevention and isolated restore evidence. This plan files
implementation work; it does not implement it or authorize any live operation.

## Scope

In: eleven one-PR library/test slices, exact REC proposal links, M01–13/T01–38/FI01–22/
P01–12 from the acceptance contract, and ledger-derived history/report/run summaries.
All implementations use synthetic values and fake providers/local isolated artifacts.

Out: live provider adapters/credentials/vault writes, root custody (#9158/#9163),
production CA/rotations/DNS/trust/deployment (#9155), freshness/revocation broker
policy (#6767, PERF-02/#9160), full global semantic/member audit (#9156), and actual
schedule/runner activation (#17142 under #13948; operations #9165). No new scheduler
issue or competing CLI. #17143/PR #17167 shipped dual-write put; do not duplicate it.

**Fresh seam warning:** current-main `fleet-secrets::BwsStore::store_inner` deletes
and recreates by name; `SecretStore::write_secret` has no native-ID/revision guard
contract. Those paths are NOT an in-place reconciliation adapter. Consume their
read/auth conventions only. Step 1 pins an explicit native-safe port and fake
capabilities; real adapter support remains #9158-owned, separately reviewed. Native
#9158 children were empty at fresh dedup; do not invent prerequisite issue numbers
or block synthetic work on an entire programme epic/PR #9245.

## Interfaces

All new module paths below are under `pkgs/fleet/crates/fleet-secrets/`.

- **Owner step 1, coordinating #9158:** canonical `model.rs` / `provider.rs` implement
  only the SEC-02/SEC-03 types/ports consumed here (null/empty/absent/inaccessible,
  native binding/revision, scope and native-safe fake update). `reconcile::contract`
  reexports those types; it MUST NOT define a competing canonical Credential/provider
  model. It adds only reconciliation-specific encrypted artifact refs, item base vs
  scope watermark, immutable plan/approval, public event/receipt schema types,
  history/journal/checkpoint/outbox/restore ports and bounded fake fault hooks.
  Step 5 implements their validation/storage without shared-interface edits.
  Every later step Requires 1.
- **Owner step 1:** module scaffolding/exports and inert placeholders for the ten
  implementation files. Only step 1 edits `src/lib.rs` and dependency manifests;
  no CLI registration or production mutation path. Later steps fill only their owned placeholder/test.
  Contract revisions are a separate prerequisite change, never parallel edits.
- **Owner step 1:** `pkgs/fleet/crates/fleet-secrets/Cargo.toml` and
  `pkgs/fleet/Cargo.lock`, selecting/pinning compatible proptest, schema/RFC8785
  and existing audited AEAD dependencies before wave 2. Consumers cannot invent
  different backends or race lockfile edits; a missing dependency is a new step-1
  prerequisite patch. No competing cryptography implementation.
- **Owner step 4:** operation/key lookup and guard implementation behind step-1 port.
- **Owner step 5:** decrypted event schema + encrypted frame/journal/anchor/outbox
  implementation behind step-1 ports. No other step defines a competing event schema.
- **Owner step 7:** deterministic logical history identity, dated zz.delete naming,
  original bindings/reason/replacement links, mirrored proof and additive repair.
- **Owner step 9:** executor wiring only; default off/no live runner/CLI entry point.
  Existing #17142 owns multi-source runner/init/cadence. Step 11 owns ledger outputs,
  not scheduler enablement or general command-registry changes (#9157/#9165).

## Steps

### Wave 1

1. **Native-safe reconciliation contracts and fake port (REC-01a).**
   - Tier: crucial. Goal: every slice shares explicit typed, native-ID-safe interfaces. Enables: 2–11.
   - Requires: none. After: none; coordinate #9158 without blocking fake-only contracts on the epic.
   - Files: `pkgs/fleet/crates/fleet-secrets/Cargo.toml`, `pkgs/fleet/Cargo.lock`, `pkgs/fleet/crates/fleet-secrets/src/lib.rs`, `pkgs/fleet/crates/fleet-secrets/src/model.rs`, `pkgs/fleet/crates/fleet-secrets/src/provider.rs`, `pkgs/fleet/crates/fleet-secrets/src/reconcile/` (new inert scaffolding; subsequent ownership below), `pkgs/fleet/crates/fleet-secrets/tests/reconcile_contract.rs`. Cites: REC-01/SEC-02/03; shared interfaces; P02/P04/P07.
   - Test first: `native_update_port_cannot_fall_back_to_delete_create` and typed-state compile/golden tests fail before reconcile module exists; a hostile fake proves generic put cannot masquerade as native-ID update.
   - Oracle: explicit contract type/enum goldens, forbidden delete/create call trace, separate item/scope identity invariants.
   - Done when: `cargo test -p fleet-secrets --test reconcile_contract` passes from `pkgs/fleet`.
   - Size: M. No new secret store, actual adapter calls, production command, schedule or provider credentials.

### Wave 2

2. **[P] Complete inventory and atomic item-base storage (REC-01b).**
   - Tier: crucial. Goal: typed completeness and protected item baselines exist independently from global scope cursor. Enables: 8–10.
   - Requires: 1 (ports/types). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/inventory.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_inventory.rs`. Cites: REC-01, FI02/FI15, P02/P07/P09.
   - Test first: `partial_page_cannot_prove_absence` and `renamed_artifact_without_checkpoint_is_not_authority` fail against inert step-1 placeholder.
   - Oracle: explicit completeness predicate and temp/rename/checkpoint prefix model, authenticated fixture manifest; no plaintext secret state.
   - Done when: `cargo test -p fleet-secrets --test reconcile_inventory` passes from `pkgs/fleet`.
   - Size: M. Encryption uses the pinned #9158 seam with synthetic local artifacts, not new live keys/vaults.

3. **[P] Pure fieldwise three-way planner (REC-02).**
   - Tier: crucial. Goal: deterministic plans/conflicts preserve typed/native fidelity without timestamps selecting truth. Enables: 8–9.
   - Requires: 1 (observation/plan types). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/planner.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_planner.rs`. Cites: REC-02, M01–07/M11/M13, FI05–06, P03.
   - Test first: `divergent_protected_fields_never_timestamp_win` fails before planner exists; add proptest generated B/L/R/mapping/clock inputs before implementation.
   - Oracle: independent Boolean truth table/reference model; exact reversible native field round trip; null/empty/absent/inaccessible distinction.
   - Done when: `cargo test -p fleet-secrets --test reconcile_planner` passes from `pkgs/fleet`.
   - Size: M. No provider calls/whole-record upsert/title-only pairing.

4. **[P] Guard, idempotency and ambiguous-receipt ledger (REC-03).**
   - Tier: crucial. Goal: stale/unguarded writes refuse and unknown outcomes reconcile before retry. Enables: 7–10.
   - Requires: 1 (native revision/operation ports). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/guards.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_guards.rs`. Cites: REC-03, FI07–09, P04/P05.
   - Test first: `external_edit_after_preflight_is_not_serialized` and `lost_create_without_lookup_is_held` fail against placeholder; fake capability defaults unguarded.
   - Oracle: conditional fake's exact revision predicate and request trace; key lookup outcome table. Named weaker approval requires residual-risk receipt and never asserts unseen edit recovery.
   - Done when: `cargo test -p fleet-secrets --test reconcile_guards` passes from `pkgs/fleet`.
   - Size: M. A Fleet lease/readback never upgrades guard capability; no generic put fallback.

5. **[P] Encrypted journal, integrity and metadata outbox (REC-04).**
   - Tier: crucial. Goal: durable encrypted append-only evidence and rebuildable metadata projection exist. Enables: 7–11.
   - Requires: 1 (journal/key/anchor ports). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/journal.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_journal.rs`. Cites: REC-04, schema v1, FI01/FI16/FI18/FI22, P01/P08/P10.
   - Test first: `append_failure_prevents_effect`, `older_valid_prefix_fails_against_independent_anchor`, `event_allowlist_rejects_secret_canary` fail before journal exists.
   - Oracle: canonical-event golden plus independent prefix/anchor model; enabled JSON Schema format validation, duplicate-key/ID rejection; AEAD fixture authentication, canary scan and event-ID projection uniqueness. Hashes of values forbidden.
   - Done when: `cargo test -p fleet-secrets --test reconcile_journal` passes from `pkgs/fleet`.
   - Size: M. Use existing crypto seam, no homegrown crypto. Document independent anchor mechanism/failure domain; absent anchor labels rollback unproven. No SQL deployment.

6. **[P] Authoritative deletion/move/resurrection classifier (REC-06).**
   - Tier: crucial. Goal: absence/error/ACL filtering never creates deletion without authority. Enables: 8–9.
   - Requires: 1 (visibility/binding/evidence types). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/deletion.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_deletion.rs`. Cites: REC-06, M08/M10–13, FI03–04/FI14, P02.
   - Test first: `same_token_two_lists_and_404_are_not_delete_proof` fails before classifier; add MBT scope/ACL/reappearance sequences first.
   - Oracle: independent deletion-authority predicate plus scope-epoch/history lifecycle model; reviewed confirmation is a typed explicit decision, not an inferred scan property.
   - Done when: `cargo test -p fleet-secrets --test reconcile_deletion` passes from `pkgs/fleet`.
   - Size: S. Pure classification; no invented ACL API or physical-delete operation.

### Wave 3

7. **Mirrored immutable history and one-sided backfill (REC-05a).**
   - Tier: crucial. Goal: history is authenticated/recoverable in every required replica before active mutation. Enables: 8–10.
   - Requires: 1, 4, 5 (types, keys/receipts and durable intent). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/history.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_history.rs`. Cites: REC-05, M05/M08–09, FI09–11/FI14, P05/P06.
   - Test first: `second_history_failure_blocks_active_write`, `existing_history_backfills_only_missing_replica`, `tampered_history_requires_additive_repair` fail before history module.
   - Oracle: authenticated snapshot equality + deterministic identity/key and forbidden-call trace. Failed second replica MUST withhold the verified-history authorization token (not merely avoid calling an active writer in this history-only module). Verify date/reason/source/destination/replacement links; never auto-edit/purge history or claim provider WORM.
   - Done when: `cargo test -p fleet-secrets --test reconcile_history` passes from `pkgs/fleet`.
   - Size: M. No active update in this slice; additive repair requires review, retains suspect evidence.

### Wave 4

8. **Native-safe create/update/retirement effects (REC-05b).**
   - Tier: crucial. Goal: approved new additions create exact-ID counterparts; existing active updates require verified mirrored history and native-ID readback. Enables: 9–10.
   - Requires: 1, 2, 3, 4, 5, 6, 7 (ports, base, plan, guard, WAL, deletion and history proofs). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/apply.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_apply.rs`. Cites: REC-05 plus additive REC-02 effects, M01–02/M05/M08, T31–32/T38, FI05/FI08–09/FI12–14, P01/P04/P06.
   - Test first: `approved_unpaired_addition_creates_only_new_counterpart`, `native_id_and_autofill_survive_stale_password_update` and `accepted_reply_is_not_readback_verified` fail before apply; fake rejects delete/create replacement of existing IDs. New additive create needs exact reviewed new-identity disposition/idempotency/readback, not old-value history.
   - Oracle: exact original native ID/URL/autofill/unknown-field projection; faulted per-provider request/receipt trace. Unrecoverable prior value holds, never fabricated history.
   - Done when: `cargo test -p fleet-secrets --test reconcile_apply` passes from `pkgs/fleet`.
   - Size: M. Default unguarded sensitive apply refuses; weaker mode separately approved/risk-labeled, never claims external-value recoverability.

### Wave 5

9. **Resumable executor and per-item checkpoints (REC-07a).**
   - Tier: crucial. Goal: exact-plan apply and restart integrate slices without cross-provider atomicity fiction. Enables: 10–11.
   - Requires: 1, 2, 3, 4, 5, 6, 7, 8 (all state/effect contracts). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/executor.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_executor.rs`. Cites: REC-07, T01–38, FI01/FI07/FI12–17, P01/P04–10.
   - Test first: `ninety_nine_commits_one_conflict_restart_replays_no_verified_effects` and `outbox_lag_cannot_reapply_item` fail before wiring.
   - Oracle: independent MBT durable-prefix reducer with fake provider call counts, item-base components and separate scope watermark. Crash before/after every request/readback/fsync/rename/transaction boundary.
   - Done when: `cargo test -p fleet-secrets --test reconcile_executor` passes from `pkgs/fleet`.
   - Size: M. Initial backup/restore gating uses an injected typed verified-fixture proof here; actual reconstruction acceptance belongs to step 10, not a reverse prerequisite. No scheduler/production CLI; exclusive scope lock does not authorize takeover of unknown operation.

### Wave 6

10. **[P] Backup/replay/isolated restore acceptance corpus (REC-07b).**
   - Tier: crucial. Goal: full protected state can be restored in isolation, corruption detected, fresh observations required before repair. Enables: future separately approved integration/operations.
   - Requires: 1, 2, 3, 4, 5, 6, 7, 8, 9 (integrated state and effect behavior). After: none.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/recovery.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_recovery.rs`. Cites: REC-04/07, FI15–20/FI22, P07–11.
   - Test first: `restored_backup_cannot_overwrite_newer_provider_revision`, `missing_key_or_anchor_cannot_report_restore_complete`, `terminal_run_replay_appends_new_run` fail before restore exists.
   - Oracle: independently constructed backup manifest and event-prefix/model state; corrupt/torn/reordered/conflicting-ID fixtures, anchor rollback and missing-channel cases. Compare reconstructed mappings/base/checkpoints/policies/operations/outbox, not just parser success.
   - Done when: `cargo test -p fleet-secrets --test reconcile_recovery` passes from `pkgs/fleet`.
   - Size: M. Missing required anchor fails full anchored restore; explicitly unanchored local replay may report only limited consistency/rollback unproven. Isolated local synthetic keys/artifacts only; no vault writes, live restore or production key export.

11. **[P] Ledger history/report and mirrored run-summary contract (REC-08 reporting slice).**
   - Tier: recommended. Goal: exact ledger-derived runs/history/diff/report and bounded mirrored summaries without recursive sync. Enables: canonical CLI/runner integration under #9157/#9165/#17142.
   - Requires: 1, 5, 9 (event schema and executor outcomes). After: #17142, soft integration only; rework if early: runner callback/trigger adapter may change, pure ledger fold unaffected.
   - Files: `pkgs/fleet/crates/fleet-secrets/src/reconcile/report.rs`, `pkgs/fleet/crates/fleet-secrets/tests/reconcile_report.rs`. Cites: spec §21.2, REC-08 scheduling consumed by #17142, FI21–22, P12.
   - Test first: `summary_counts_match_ledger_and_never_recurse`, `one_mirrored_summary_per_run_on_retry`, `note_budget_spills_to_verified_sidecar` fail before report exists.
   - Oracle: independent ledger-fold golden/counts, fake destination size budget/readback, event-generation exclusion and redaction canaries.
   - Done when: `cargo test -p fleet-secrets --test reconcile_report` passes from `pkgs/fleet`.
   - Size: M. Data/proposed command outputs only; no duplicate timer/runner, no actual mirrored store writes.

Critical path: 1 → 4 or 5 → 7 → 8 → 9 → 10 (6 sessions).
Peak parallelism: 5 read/write-disjoint slices in wave 2; cap 5 writers, batch if lower.
Estimate: 11 implementation sessions over 6 waves, plus integration review. Ten
crucial, one recommended; no contingent step is silently filed or required.

## Deferred decisions

- **Q1 AEAD/artifact local transaction backend:** default existing #9158 encryption seam + fsync/rename/directory-fsync and local checkpoint transaction. Step 1 pins ports; step 2 selects concrete existing mechanism before step 8. If changed: steps 2/5/9/10 fixture adapters change; no live migration.
- **Q2 independent anchor:** default limited local consistency until independently protected head acknowledged. Step 5 selects/test-documents mechanism before step 10 claims anchored restore; reversal changes only journal/recovery ports/fixtures. No unsupported anti-host-compromise claim.
- **Q3 real provider native update/guard support:** default unguarded/unsupported, no name-only put fallback. Step 4 records capability evidence shape; real #9158 adapters settle support before later live integration, never before synthetic model work. Different result changes descriptor tests, not merge truth table.
- **Q4 runner wall-clock/surface:** #17142 owns multi-source init/cadence; this plan doesn't create/alter an actual schedule. Step 11 consumes its eventual callback before separate #9165 rollout. Different result changes integration glue only; schedule registry updates are mandatory at activation.

No owner-answer gate. Defaults are agent-preliminary/reversible, not expert approval.

## Tests and evidence

All done commands above are **future worker commands, not executed by this design
run**; workers write failing tests first (missing module/placeholder at planned SHA),
then implement and record red→green output in their own PR evidence (no shared
append-only documentation file). Cargo runs from `pkgs/fleet` through
`~/tools/fleet-build-lock`, narrow named integration test only; never bypass broker
or sccache. Current-main registry entry `fleet.rust` already includes
`pkgs/fleet/crates/*/tests/*.rs` and runs workspace `--all-targets` through
`.github/workflows/fleet-rust-tests.yml`; these files extend that existing suite,
not eleven new suites. Each worker verifies current venue/path match and actual
PR execution evidence. No shared registry edits are needed by these steps.

Use proptest for typed merge/inventory invariants, MBT for durable-prefix/executor
behavior, and named independent oracles above. P01–12 are obligations until those
implementation checks run. This dispatch only runs the finite local design experiment,
plan checker, JSON/artifact syntax/link checks and independent read-only reviews;
it does not claim real crypto, fsync, provider-CAS, fault-replay or restore execution.

## Rollout and rollback

Library off/no mutation entry point. Merge each implementation separately when its
own evidence passes; production rollout under #9155 remains separately authorized.
Back out inert code in reverse dependency order; preserve encrypted journals/history
and schema readers. Runtime correction is new reviewed forward event, never deletion
of history or reset of baseline from a stale backup. No existing draft PR merge is a
blanket prerequisite or production permission.

## Risks

- Name-only existing write code deletes/recreates: step-1 native-safe port rejects it.
- Real adapters may lack CAS/lookup: default hold; named weaker mode honest risk, no
  liveness/external-edit-recoverability promise (step 4).
- Crypto/journal backend/anchor semantics can invalidate recovery: pinned ports,
  isolated fault corpus, explicit limited guarantee (steps 2/5/10).
- Old 157-proposal global manifest still has unresolved outcomes: this is scoped
  publication with separate numeric receipts, not fabricated global coverage (#9156).
- CI drift: workers verify existing fleet.rust glob/venue against current main;
  no blanket claim of tests run from registration alone. No schedule activation here.

## Progress

- 2026-12-02: dispatch-26810 resumes existing draft #9245 at preserved head; read-only Summit map/dedup done; scoped contract and granular plan drafted. #9159/#9155 stay open.
- 2026-12-02: independent Summit acceptance and cold handoff reviews agree after must-fixes; 11 native children/35 hard edges and live tasks 26812–26822 verified, including independent parent readback. #9159 design criteria checked, implementation open; PR #9245 remains draft. Progress: [domain](https://github.com/developing-today/code/issues/9159#issuecomment-7343949548), [programme](https://github.com/developing-today/code/issues/9155#issuecomment-7343949662).

## Delivery table

All eleven are native sub-issues of [#9159](https://github.com/developing-today/code/issues/9159).
Every hard Requires edge was realized through GitHub's dependencies API and every
corresponding broker issue block was read back. Queue is `repo-health-code-pilot`,
kind `feature_slice`, exact dedupe `repo-health:v1:slice:developing-today/code:issue:<N>:slice-1`.
Readbacks observed 2026-12-02 11:19–11:22 UTC; statuses may later change normally.

| Step | Proposal slice | Native issue | Live task | Readback |
|---|---|---|---|---|
| 1 | REC-01a contracts/ports | [#18363](https://github.com/developing-today/code/issues/18363) | 26812 | queued; no hard prerequisite |
| 2 | REC-01b inventory/base | [#18366](https://github.com/developing-today/code/issues/18366) | 26813 | blocked on 1 |
| 3 | REC-02 planner | [#18372](https://github.com/developing-today/code/issues/18372) | 26814 | blocked on 1 |
| 4 | REC-03 guards/receipts | [#18364](https://github.com/developing-today/code/issues/18364) | 26815 | blocked on 1 |
| 5 | REC-04 journal/outbox | [#18368](https://github.com/developing-today/code/issues/18368) | 26816 | blocked on 1 |
| 6 | REC-06 deletion | [#18367](https://github.com/developing-today/code/issues/18367) | 26817 | blocked on 1 |
| 7 | REC-05a history | [#18371](https://github.com/developing-today/code/issues/18371) | 26818 | blocked on 1,4,5 |
| 8 | REC-05b native-safe effects | [#18365](https://github.com/developing-today/code/issues/18365) | 26819 | blocked on 1–7 |
| 9 | REC-07a executor | [#18369](https://github.com/developing-today/code/issues/18369) | 26820 | blocked on 1–8 |
| 10 | REC-07b replay/restore | [#18370](https://github.com/developing-today/code/issues/18370) | 26821 | blocked on 1–9 |
| 11 | REC-08 ledger/report | [#18373](https://github.com/developing-today/code/issues/18373) | 26822 | blocked on 1,5,9 |

[Structured publication receipt](../../doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/evidence/reconciliation-publication-26810.json).
Issues pin reviewed design commit `fc6f7b7ccf0b2b85774e43b6f13ca857a9796ec1`.
No duplicate scheduling issue: #17142 remains the runner/cadence owner. A proposal
ID, enqueue acknowledgement or terminal task was never counted as live coverage.
Dependency registration used explicit by-ID claims of these newly published tasks
only, then blocked/released every dependent claim; implementation was not started.
Native blockers must be revalidated on later dispatch even if a broker TTL expires.
