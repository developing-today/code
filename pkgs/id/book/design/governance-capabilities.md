# Design: governance as capabilities

ID worlds name governance actions as attenuable capabilities. Tracking issue [#18842](https://github.com/developing-today/code/issues/18842) (IDEA-0477 + IDEA-0509) follows [Research: history](../research/research-history.md) (Track A) and [Research: gaps](../research/research-gaps.md) (Track I §2): governance should be exercised through world rules, not operator shell access. This chapter separates the implemented foundation from the remaining action migration.

## Governance vocabulary and current runtime

`id-caps::governance::GovernanceScopes` recognizes eight action bits plus `DELEGATE`. Its moderator preset is actions 1–5 only. No action implies another, particularly **succeed**. Attenuation requires `DELEGATE` and a subset of the holder's bits.

| Action            | Meaning                                                | Current runtime                                                                                                             |
| ----------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| **flag**          | Raise a safety report                                  | In-world safety report facts exist; existing entry-point authorization is not migrated to explicit bearer governance grants |
| **hide**          | Suppress content pending decision                      | No explicit bearer-governance hide operation                                                                                |
| **close-report**  | Decide a report (`Actioned`, `NoAction`, `Duplicate`)  | Signed `SignedClosure` / `ClosureLog` in the operator directory; not an explicit bearer governance use                      |
| **decide-appeal** | Decide a contested action                              | Signed `SignedAppeal` / `AppealLog`; reversal remains a separate authorized operation                                       |
| **revoke**        | Remove a capability tree                               | World journal `Revoked`; existing role/admin and participant moderation paths remain                                        |
| **admit**         | Lift an account's expulsion                            | `WorldHandle::admit`, journal `Admitted`, persist-before-apply; existing `Authority` gate                                   |
| **expel**         | Remove an account and revoke its live capability trees | `WorldHandle::expel`, journal `Expelled` plus revocations, mint refusal until readmission; existing `Authority` gate        |
| **succeed**       | Transfer world succession                              | Explicit SUCCEED grants can be provisioned and authenticated; **no succession-transfer runtime yet**                        |

Expulsion differs from revocation: expel blocks new capabilities acting for the account, whereas revoke disables one capability tree. Readmission does not resurrect revoked capabilities.

## Explicit bearer grant foundation

WorldCore keeps immutable governance assignments keyed by existing participant ID. Old journals and participants with no assignment have no explicit governance actions. Ordinary participant delegation copies no governance grant. No raw caller-asserted scope set is accepted as authority.

`WorldHandle` exposes three narrow operations:

- **`trusted_bootstrap_governance(Authority, target_bearer, scopes)`** is a deliberately named **trusted host root bootstrap** boundary. It accepts process `Admin` only (already authenticated by the embedding host); signed authorities cannot bootstrap. It authenticates the target bearer and may explicitly provision SUCCEED. It is not inferred from Admin's governance mapping and has no new network endpoint. An embedding transport must not expose it to ordinary callers.
- **`delegate_governance(issuer_bearer, target_bearer, scopes)`** authenticates both bearers, requires a live explicit issuer grant containing DELEGATE, and only assigns a subset. It records the governance parent, independent of the ordinary participant capability parent. Requiring the recipient bearer is intentionally narrower than accepting a guessed participant ID; issuance/transport ergonomics are not added here.
- **`authorize_governance(bearer, required)`** returns the authenticated participant ID only when its effective explicit grant covers the requirement. It changes nothing. Future effect commands must repeat authorization inside their serialized actor mutation; a preflight result is not durable authority and does not transfer succession.

Each participant can receive **one assignment only**, including empty assignments. Neither bootstrap nor delegation replaces an assignment. This keeps provenance unambiguous, prevents ancestry cycles and replacement escalation, and leaves grant replacement/rotation for a separately designed operation. Revoking and minting a new participant is possible through the existing host surfaces; revoked grants never revive.

Use and delegation require the participant bearer to remain valid in this world. Governance ancestry also remains live: the effective scopes intersect every governance ancestor, and revocation or expiry anywhere in its participant capability ancestry disables descendant use, even across independent participant trees. Thus delegation cannot outlive the authority it came from. Scopes are not silently unioned from multiple assignments.

## Persistence and reconstruction

`JournalEntry::GovernanceGranted { participant_id, scopes, delegated_by }` is written **before** an assignment becomes usable. `delegated_by: None` records trusted bootstrap; `Some(id)` records an attenuating governance parent. An append failure never widens in-memory authority. Journal version 28 is required; older readers refuse the new fact instead of discarding its provenance.

Replay validates recognized bits, known participant IDs, uniqueness, existing parent grants and DELEGATE/subset attenuation. It admits expired or revoked assignments structurally because checkpoints retain those facts; live authorization still rejects them. Checkpoints re-emit assignments after participant records and in governance ancestry order, even when a newer participant delegated to an older participant ID. Governance authority is host journal state, not guest snapshot state.

The existing journal/version upgrade, writer lease and replica mutation fences apply to grant mutations. No grants in an older journal means empty, never a role-derived default.

## Transitional authority mapping remains unchanged

`Authority::governance_scopes` maps process Admin to `OPERATOR_GOVERNANCE`: recognized actions **except SUCCEED**. A signed key belonging to a directory moderator maps to `GovernanceScopes::MODERATION`; other keys map to empty. The explicit bearer grant path is separate. Bootstrap is an explicit root-provisioning privilege, not an implicit SUCCEED action.

`WorldActor::require_governance` continues to guard existing Authority-based operations. The three world-policy changes guarded by `require_moderation` (isolation, cross-world writes, file scope) remain on the whole moderation neighbourhood. `WorldScopes::MODERATOR` participant behavior is unchanged. Existing admit/expel and moderation commands do not yet consume the new explicit bearer grants.

## Existing transparency facts and remaining migration

`TransparencyAction::ParticipantRevoked` replays world revocations. `ReportClosed` projects signed closures, and `AppealDecided` projects signed appeal decisions, naming contested action hashes. `SignedAppeal`, `SignedClosure` and their signatures remain relevant: moving custody into world records must not weaken authenticity.

The target contract remains: every governance action is a declared, journaled capability use. Remaining work includes:

1. A serialized, journaled **succession transfer** operation, rechecking a live explicitly granted SUCCEED bearer at the effect boundary. This foundation does not choose successor replacement or rotation semantics.
2. Wiring explicit bearer governance authorization into existing admit/expel/revoke and moderation effect commands, without widening legacy roles.
3. Migrating closure/appeal operator-file custody to in-world records and participant-visible transparency, retaining signatures.
4. Completing any missing actions such as hide. No claim is made that the vocabulary alone implements those actions.

Grant-level abuse controls belong to [#18853](https://github.com/developing-today/code/issues/18853), separately from this authority foundation.

## Change log

- 2026-12-05 (oc-code-02, #18842): Clarified/superseded the original vocabulary-only status and absent-admit/expel table with the implemented membership runtime and explicit bearer-grant foundation. Kept Authority mappings unchanged and succession transfer explicitly deferred. [Design record](../../../../doc/2026-12-05T19-25-00Z_design_governance_grants/2026-12-05T19-25-00Z_design_governance_grants.md).

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for capability wants, scopes, and attenuation alongside `crates/id-caps/src/governance.rs`.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host Plaza ABI v1 boundary governing world-facing capability calls (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC`, plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC`, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
