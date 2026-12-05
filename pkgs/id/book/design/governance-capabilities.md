# Design: governance as capabilities

This chapter is a design record: it states the governance capability set for ID worlds — the named actions by which a world is moderated and governed — and maps every governance fact that exists on main today onto the capability use that authorizes it. It names its tracking issue, [#18842](https://github.com/developing-today/code/issues/18842) (IDEA-0477 + IDEA-0509), and its source chapters, [Research: history](../research/research-history.md) (Track A) and [Research: gaps](../research/research-gaps.md) (Track I §2), which hold the reasoning (the LambdaMOO wizard lesson: governance exercised through operator shell access is governance outside the world's own rules). Nothing in this chapter describes shipped behaviour beyond the existing facts it maps: no governance capability type exists in any crate today, and this record is the artefact the follow-up code slice in `id-caps` is checked against.

## The discrepancy this record resolves

The substrate is real but fragmented, and the fragments disagree about where authority lives. Moderation today is **role-based**: `WorldActor::require_moderation` in `pkgs/id/crates/id-worlds/src/world/actor/execution/moderation.rs` admits `Authority::Admin` or a signed key whose account the directory marks as moderator, and `require_ownership` checks group `Level::Admin`. The capability vocabulary, by contrast, already has a scope bit for the neighbourhood — `WorldScopes::MODERATOR` in `pkgs/id/crates/id-caps/src/world_scopes.rs`, attenuable through `WorldScopes::attenuate` — but the bit names no actions: flag, hide, appeal, admit and expel are not scopes, and nothing in `id-caps` or `id-grants` names a governance action as a grantable, attenuable capability. Meanwhile the record half of governance is substantially built, but as **operator-side signed logs on the host filesystem**: `AppealLog::load(operator_dir)` (`safety_appeal.rs`) and `ClosureLog::load(operator_dir)` (`safety_review_queue.rs`) read from an operator directory — exactly the host-shell adjacency the source chapters say governance must not require. **The contract is: every governance action is a declared, journaled capability use, exercised in-world by a holder of the relevant grant; the records below are its facts, and no governance action requires host shell access.**

## The governance capability set

One capability set, eight named actions. Each action is a capability use: it is held as a grant, presented at use, attenuated only downward, and journaled when exercised. The set is stated here so a later type in `id-caps` can be checked against it name for name.

| #   | Action            | What it does                                                                                                | State on main                                                                                                                                         |
| --- | ----------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | **flag**          | Raise a safety report against a participant or object                                                       | Record exists (`Closure.report_id` is decided against); the raising use is not a named capability                                                     |
| 2   | **hide**          | Suppress content from the world's views pending decision                                                    | Not implemented as a capability use                                                                                                                   |
| 3   | **close-report**  | Decide a report: `Actioned`, `NoAction` or `Duplicate` (`ClosureDecision`, `safety_review_queue.rs`)        | Record exists as a signed operator log entry (`SignedClosure`); authority is the role model, not a presented grant                                    |
| 4   | **decide-appeal** | Decide an appeal contesting an earlier action (`TransparencyAction::AppealDecided`)                         | Record exists (`SignedAppeal`, `AppealLog`); a reversal is a separate action through the role model, never automatic                                  |
| 5   | **revoke**        | Revoke a participant's capability (journal `Revoked`, surfaced as `TransparencyAction::ParticipantRevoked`) | Journaled today; the revoking authority is recorded as `WorldActor` (`Admin` or `Moderator { participant_id }`), not as a grant presentation          |
| 6   | **admit**         | Admit a participant to the world                                                                            | Absent — membership change today is directory/group administration, not a journaled capability use                                                    |
| 7   | **expel**         | Remove a participant from the world                                                                         | Absent — code search finds `expel` only in research chapters and the idea inventory, zero hits in `pkgs/id` crates                                    |
| 8   | **succeed**       | Transfer world succession to a successor holder                                                             | Absent — no world-level primitive exists; the nearest analogue is account-level `RecoveryRotation` in `id-directory/src/keyset.rs`, a different layer |

## The mapping: existing facts, authorizing uses

Every governance fact that exists today maps to exactly one action in the set. A fact with no authorizing use is a gap this record names; a use with no fact is future work, filed from this record, not improvised.

| Existing fact                                                                                      | Where it lives                                                                                              | Authorizing capability use                                                                                                                      |
| -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `TransparencyAction::ParticipantRevoked { journal_line, participant_id, by, at_ms }`               | `id-worlds/src/safety_transparency.rs`, replayed from the world journal by `replay` / `replay_with_appeals` | **revoke** — `by: WorldActor` is the transitional record of the authority; under this contract it becomes the presented grant's holder          |
| `TransparencyAction::ReportClosed { sequence, report_id, moderator, decision, at_ms }`             | `safety_transparency.rs`, projected from the closure log                                                    | **close-report** — `moderator` is the deciding key; the decision is a `ClosureDecision`                                                         |
| `TransparencyAction::AppealDecided { sequence, appeal_id, contested, moderator, decision, at_ms }` | `safety_transparency.rs` (#14467)                                                                           | **decide-appeal** — `contested` is the action hash of the action the appeal contests, so an appeal names its target by hash, not by description |
| `SignedAppeal` / `AppealLog`                                                                       | `id-worlds/src/safety_appeal.rs` — `SignedAppeal::sign` / `verify`, log loaded from `operator_dir`          | The **flag**-side record for appeals: filing an appeal is a participant use; deciding it is **decide-appeal**                                   |
| `SignedClosure` / `ClosureLog` / `Moderators`                                                      | `id-worlds/src/safety_review_queue.rs`                                                                      | The record **close-report** writes; `Moderators` is the transitional role set the grant set replaces                                            |
| `WorldScopes::MODERATOR` + `attenuate`                                                             | `id-caps/src/world_scopes.rs`                                                                               | The transitional authority token: a single bit standing in for actions 1–5 until the named set lands as its own type                            |

## Journal events

Under this contract a governance action is not complete until it is a journal fact. The journal (`id-worlds/src/world/journal.rs`, `JournalEntry` / `CoordinatorJournalEntry`) already carries capability revocation — that is what `ParticipantRevoked` replays from. The event rule for the remaining actions:

- **close-report** and **decide-appeal** become journal events in the world they govern, carrying the same fields their transparency projections carry today (report/appeal id, deciding holder, `ClosureDecision`, world-clock time). The transparency view then replays all three actions from one source — the journal — instead of projecting two of them from operator-side logs.
- **admit**, **expel** and **succeed** are new journal events, designed with the code slice that implements them; this record fixes only their names, their capability-gated character, and that expulsion is distinct from **revoke** (revoke removes a capability; expel removes the participant).
- An action taken with no journal event did not happen, however it was taken. A governance path that bypasses the journal — including any future operator tooling — is a defect against this record.

## From operator directory to in-world records

The migration the mapping implies, stated as obligations:

- **The logs move in-world.** `AppealLog` and `ClosureLog` load from an operator directory on the host filesystem today. Under this contract their contents are world records: filed appeals and closures live with the world's own state, readable through the transparency view by participants, not only by whoever holds the host directory.
- **Signatures stay.** Both logs are already signed (`SignedAppeal`, `SignedClosure`, each capped at `MAX_CLOSURE_BYTES`-style bounds). The migration changes custody, not authenticity: a record's signer remains the deciding or filing key.
- **No shell step remains.** Filing, deciding, reading and replaying governance records must all be reachable as in-world operations. If any step still needs host shell access when the code slice lands, that step is the slice's unfinished remainder and is filed as such.

## Attenuation

Governance grants attenuate like every other capability in `id-caps`: a holder may pass on a subset, never a superset — the rule `WorldScopes::attenuate` already enforces for scope bits (`None` unless the holder includes `DELEGATE` and the requested set is a subset). Applied to the named set: a moderator grant covering **flag** and **close-report** cannot be attenuated into one covering **decide-appeal** or **expel**, and **succeed** is never implied by any combination of the other seven — succession is granted explicitly or not at all.

## Authority mapping

`Authority::governance_scopes` (`id-worlds`, `world/mod.rs`) says which governance actions a request's authority carries. The process admin token carries `Authority::OPERATOR_GOVERNANCE`: every recognized action except **succeed**, because an operator token that silently carried succession would break the rule above. A signed key whose account the directory marks moderator carries the transitional moderator preset (`GovernanceScopes::MODERATION`, actions 1 to 5), and any other key carries nothing. `WorldActor::require_governance` refuses a request whose authority lacks an action and names the missing action in the refusal.

The three world-policy changes that `require_moderation` guards (isolation, cross-world writes, file scope) are policy, not governance actions, so they stay on the whole moderation neighbourhood: `require_moderation` is `require_governance` over `GovernanceScopes::MODERATION`, with the same refusal text as before. The capability path (`WorldScopes::MODERATOR` on a presented token) is unchanged.

## What this record is not

- **Not the code slice.** The follow-up this record scopes is one code change: the governance actions as a capability vocabulary in `id-caps` alongside `WorldScopes`, with `require_moderation` gated on the presented grant. Admit/expel/succeed runtime work is filed separately from this record, after that slice.
- **Not a claim about today's authority.** Until that slice lands, moderation authority is the role model described above; this record is the contract that state is measured against, in the same sense as [Design: the hosting-shape contract](hosting-shapes.md).
- **Not the abuse-controls surface.** Rate and grant-level abuse controls are #18853 (IDEA-0510), a separate obligation that builds on the capability vocabulary this record names.
