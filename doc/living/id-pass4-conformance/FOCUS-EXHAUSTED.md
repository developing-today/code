# Pass 4 conformance: bounded focus complete

This records the four local conformance series in
[#27630](https://github.com/developing-today/code/issues/27630). The linked
Fleet receipts are exact-head checks for the implementing PRs, not measurements
of a deployment.

| Series               | Boundary pinned                                                                                                                                                                                                                       | Evidence                                                                                                                                                                                             |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Jini lease           | An unsupported wire version is `LeaseError::UnsupportedVersion`; corrupt canonical bytes remain a codec error. A local lease includes its grant instant and excludes its deadline.                                                    | [Reference #27707](https://github.com/developing-today/code/pull/27707), [22 lease tests](https://github.com/developing-today/fleet/actions/runs/50299495635).                                       |
| Lease policy and DRF | Local owner and petname scopes never enter expiring policy. At equal positive dominant shares, ascending tenant ID wins regardless of insertion order or whether CPU or RAM dominates.                                                | [Scheduler witness #27785](https://github.com/developing-today/code/pull/27785), [16 quota tests plus one local-ownership test](https://github.com/developing-today/fleet/actions/runs/50311691052). |
| IDBM migration       | Invalid sealed framing is `InvalidSealedFormat`, not a checksum or a migration-plan version error. A corrupt staged payload cannot install the target; restart can recover the planned and staged states.                             | [Reference #27750](https://github.com/developing-today/code/pull/27750), [29 core/store tests](https://github.com/developing-today/fleet/actions/runs/50304907531).                                  |
| Journal maintenance  | Handover/reopen retains the active witness policy; strict-chain reconciliation fences the old writer. A prune tombstone's bytes and ID are unchanged by signer order but differ when another valid signer set signs the same payload. | [Ordering witness #27797](https://github.com/developing-today/code/pull/27797), [12 journal-maintenance tests](https://github.com/developing-today/fleet/actions/runs/50314421511).                  |

The final receipt checks the affected Rust sources for the Edition 2024
reserved `gen` spelling. It does not change scope rules, schedule production
leases, run migration jobs, or verify live handover gossip. The remaining
implementation work stays under [#27653](https://github.com/developing-today/code/issues/27653).
