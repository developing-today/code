# `receipt` family

Contract owner: REL-03 (#9513), `fleet-queue/src/work/operations/idempotency.rs`
(`OperationLedger`, `StoredReceipt`, `Acceptance`).

`cases.json` holds the golden `fleet.command/v1` envelope (the same
envelope the `command` family pins, digest included) and the
presentations made from it: a first acceptance, a replay under a new
operation id and delivery, a conflicting intent (the altered
precondition and its own golden digest, again from the `command`
family), a second key, and a legacy record.

The receipt is keyed by the scope tuple — principal, authority,
idempotency key — never by the key alone: the same key under two
principals is two operations. A replay of the same intent writes
nothing and hands nothing off twice; a different intent under a
stored scope is a conflict that names only the stored operation.
The identity block fixed at first acceptance is byte-stable for the
life of the operation: status moves and effect evidence never touch
it. Records from before this contract come back `uncertain`, never
as a matching replay.
