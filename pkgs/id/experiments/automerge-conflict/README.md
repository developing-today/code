# Automerge scalar conflict experiment

An isolated fixture for #22345 and #23007 based on the upstream
[conflict guide](https://automerge.org/docs/reference/documents/conflicts/)
and pinned to [Automerge 3.5.0](https://github.com/automerge/automerge/releases/tag/js%2Fautomerge-3.5.0).
Offline replicas independently replace the same numeric field. Reverse merges
must agree on the visible result while exposing both original alternatives.
Saving and reopening preserves the conflict. A deliberate third value clears
the current conflict without dropping the original changes from history.

In Fleet scratch, install exactly `@automerge/automerge@3.5.0` with package
lifecycle scripts disabled, then run `bun verify.mjs`. Success emits
`AUTOMERGE_CONFLICT_OK`. This does not claim that ID should adopt Automerge,
that its merge order is an application policy, or that it provides
authorization, production integration, interoperability or performance.

## Verification harness (`verify.mjs`) & experiment boundary

- **Assertions exercised:** starts from `{ priority: 0 }` (actor `"0001"`), forks concurrent edits `priority = 10` (`"0002"`) and `priority = 20` (`"0003"`), merges in both orders (`"0004"`/`"0005"` vs `"0006"`/`"0007"`), checks symmetric visible value, sorted `getHeads` equality, and `getConflicts` alternatives `[10, 20]`, round-trips through `save`/`load`, resolves to `priority = 15` (clearing conflicts while retaining all `4` changes), and verifies the reopened document.
- **Success output:** prints `AUTOMERGE_CONFLICT_OK` followed by JSON `{ "version": "3.5.0", "alternativesBeforeResolution": [10, 20], "resolvedValue": 15, "retainedChanges": 4 }`.
- **Host ABI & capability boundary:** Standalone Node/Bun experiment with no `app.toml` manifest, no [`plaza_*`](../../examples/roc-world/ABI.md) or [`web_*`](../../examples/roc-web-wasm/ABI.md) Wasm exports, and no [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability declarations.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are cataloged in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (`07:17 UTC`) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (`08:41 UTC`) + `workflow_dispatch` (`5`–`60` minute per-job timeouts).
