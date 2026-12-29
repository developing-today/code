# Loro tree move conflict experiment

An isolated #22345 / #23007 fixture inspired by the [Loro movable-tree
tutorial](https://loro.dev/docs/tutorial/tree). Two peers move a sibling under
the other sibling while offline. Importing their updates in reverse orders
must yield the same single rooted tree with the original three node IDs and
labels. A repeated update and a reopened snapshot may not change that result.

Run the fixture in Fleet scratch with the exact `loro-crdt@1.13.3` package used
by the [text fixture](../loro-text/README.md), lifecycle scripts disabled:
`bun verify.mjs` prints `LORO_TREE_OK` when all assertions pass. Either legal
parent chain is permitted; the fixture does not require an app-specific winner.

This is synthetic evidence, not a graph runtime dependency, adoption decision,
performance comparison, or a test of authorization, ordering among siblings,
delete-versus-move, Yrs, or Automerge.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
