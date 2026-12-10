# FDR-0005 — Fleet closure attribution without a general init contract

- **Date:** 2026-12-04
- **Status:** accepted
- **Owner:** Fleet queue maintainers
- **Decision maker:** agent-next-23-local, applying FDR-0013 to the unresolved choice in #9178 §5
- **Scope:** attribution for issue/PR close and reopen operations performed through `fleet gh`
- **Supersedes:** the broad proposal recorded below in #9178 §5; this record does not adopt general fleet-init or all-mutation transaction logging
- **Superseded by:** none
- **Related records:** FDR-0010 (completion evidence), FDR-0013 (no owner-decision gates)
- **Implementation:** [#9221](https://github.com/developing-today/code/issues/9221) and merged PRs [#11440](https://github.com/developing-today/code/pull/11440) (reason-required closes and closure records) and [#17132](https://github.com/developing-today/code/pull/17132) (backup); remaining run-ID change [#19493](https://github.com/developing-today/code/issues/19493)

## Context

The automation that closed [#9155](https://github.com/developing-today/code/issues/9155) during an active bound Summit run was not identifiable from the GitHub timeline. The original proposal in [#9178 §5](https://github.com/developing-today/code/issues/9178) called for a general `fleet init`, run identity on GitHub mutations, and a complete backed-up transaction log ingestible by Atlas. The incident concerns a close operation; a general contract for reads and unrelated writes would add scope without improving that specific attribution path.

The closure-specific implementation now writes `fleet-closure/v1` records to `closure-records.jsonl`, exposes them through `fleet gh closures`, and includes the file in the Fleet backup set. Records currently include item, actor binding, reason, and time, but `binding.run_id` remains null until a general init exists.

## Decision

Narrow the proposal to Fleet-mediated issue and PR close/reopen operations:

1. **Scope.** `fleet gh issue close`, `fleet gh pr close`, and their reopen paths are covered. Reads, comments, body edits, unrelated GitHub mutations, and operations performed directly through GitHub UI/API are outside this decision. The Fleet entry point is the attribution boundary.
2. **Identity contract.** Do not require a separate `fleet init` command. Use an inherited `FLEET_RUN_ID` when one exists; otherwise generate a unique opaque ID for the closure operation. Preserve worker, lane, task, session, and user bindings when available. Missing optional context does not block a close.
3. **GitHub carriage.** Keep the existing reason-required close comment and `fleet-closure/v1` record. The record's target, reason, timestamp, actor binding, and non-null run ID are the attribution artifact; do not add hidden markers to issue or PR bodies.
4. **Transaction record.** Keep the closure-only JSONL record at the Fleet state path and include it in the existing backup set. Do not create a general log for all Fleet transactions and do not add an Atlas ingestion pipeline for this closure-specific record.
5. **Adoption boundary.** The reason-required close and closure-record path already landed in #9221; PR #17132 added backup coverage. #19493 implements the remaining non-null run ID. No additional implementation issues are needed for the narrowed decision.

A direct GitHub UI/API close is outside this Fleet-specific guarantee. If a closure record cannot be appended after the GitHub operation, Fleet reports an unresolved result so the caller re-reads the target and record; it must not blindly retry the close. The historical #9155 close remains unattributed because its action predates this record.

## Options considered

| Option                                                                                                    | Decision                                                                                                               |
| --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Full proposal: general init, run identity on every mutation, complete transaction log and Atlas ingestion | Rejected as broader than the incident and the existing closure-specific path.                                          |
| Mutations-only run identity and a complete log for all writes                                             | Rejected for the same reason; unrelated comments, edits, and reads do not help identify a Fleet close.                 |
| Closure-specific record with an operation ID and existing actor/task/session binding                      | Accepted. It records the operation that caused the incident and uses the existing reason, query, and backup machinery. |
| No attribution record                                                                                     | Rejected; it leaves future Fleet closes as timeline-only events.                                                       |

## Evidence and rationale

- PR #11440 merged the reason-required close path and `fleet-closure/v1` record.
- PR #17132 merged the closure log into the Fleet backup set.
- `pkgs/fleet/crates/fleet/src/gh_closure.rs` currently records `worker`, `lane`, `task_id`, `session_id`, and `user`; its `run_id` is still null.
- The existing `fleet gh closures` query is the lookup path; no new general transaction store is needed for the close/reopen scope.

This decision is an inference about sufficient scope: a unique operation ID plus existing task/session binding makes a Fleet-mediated close traceable without requiring every Fleet caller to adopt a new initialization contract. The record does not claim attribution for direct GitHub actions or for the historical #9155 event.

## Monitoring and revisit triggers

Reopen this decision if a Fleet-mediated close cannot be tied to its `fleet-closure/v1` record, or if a concrete incident demonstrates that a non-closure Fleet mutation needs the same attribution. The #19493 implementation must test inherited IDs, generated IDs, and distinct generated IDs across separate operations. The closure log remains backed up through the existing Fleet backup path.
