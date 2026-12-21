# ID offline preparation and bounded reconnect

Coda evaluation for [#27644](https://github.com/developing-today/code/issues/27644).
The [research supplement](../../20261218080301_research_supplement-coda-disconnected-operation-sosp91/README.md)
separates preparing a cache, operating disconnected and reintegrating local
changes. Use that separation for ID, not Coda's filesystem or trust model.

| Phase                     | Existing ID boundary                                                                                                                                                   | Decision                                                                                                                                                                   |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Prepare before disconnect | Browser and native saved working-set planners accept a bounded ordered set, compare live authorization with local readback, and project ID/status rather than values.  | Use an explicitly selected working set instead of predictive hoarding by default. A cache hit cannot establish fresh authorization.                                        |
| Keep working disconnected | Local saved content and pending edits are not the hosted authority. Editor reconciliation lives under [#26263](https://github.com/developing-today/code/issues/26263). | Preserve pending work and identify the last known remote version. Keep offline-unverified separate from denied, missing and over-budget.                                   |
| Reconnect                 | The durable envelope outbox in `id-sync` records restart-safe delivery, with delivered/refused/retry outcomes, for its own envelope and signed-artifact payloads.      | It is a precedent for durable retry, not the editor's transport. Evaluate bounded replay independently in the editor; don't reuse a queue merely because it persists jobs. |

## Acceptance to add to existing tracks

- For the readiness affordance under [#26251](https://github.com/developing-today/code/issues/26251),
  load a saved selection offline, reconnect with one unchanged record, one
  newer remote value and one no-longer-authorized record. Only unchanged,
  freshly granted local readback may immediately be reported ready; the
  other statuses must not expose values or reasons from outside the selection.
  Keep the existing selection contract in
  [#21852](https://github.com/developing-today/code/issues/21852).
- For reconciliation under #26263, pause a synthetic reconnect after one
  bounded batch, retain its receipt, restart, then retry and drain. Compare
  the final accepted edit set and remaining local conflict copies to one
  uninterrupted run. Report queue age, work and encoded bytes per batch,
  duplicate acknowledgements and user-visible refusals separately. A conflict
  must not be reported as a completed upload or lose the local draft.

Do not set a global batch size or adopt automatic conflict merging based on
the Coda analogy. Those need an observed workload and existing admission and
conflict rules. This is a proposed acceptance sequence, not evidence of
measured slow-link behavior or cross-device offline editing.
