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

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are cataloged in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
