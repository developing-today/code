# Yrs and Yjs v1 update interoperability experiment

Isolated fixture for #22345 and #23007. The [upstream Yrs JavaScript
bindings](https://github.com/y-crdt/y-crdt/tree/main/ywasm) exchange v1 binary
updates with Yjs. Both replicas independently insert at the same ASCII text
position. Each must retain the two edits exactly once; each engine then
reopens the result from the other engine's full update.

Run `bun verify.mjs` in Fleet scratch with exactly `yjs@13.6.27` and
`ywasm@0.28.2` installed with lifecycle scripts disabled. Actual success emits
`YRS_YJS_V1_OK`. This checks one synthetic ASCII text scenario through the
WebAssembly binding, not protocol v2, rich text, Unicode offsets, awareness,
network reliability, adoption, or production permissions.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
