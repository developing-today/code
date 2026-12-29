# Loro text conflict experiment

An isolated test for #22345 using Loro 1.13.3, the version pinned in a
[Loro upstream example](https://loro.dev/blog/v1.0). It uses the
[document snapshot and incremental update API](https://loro.dev/docs/api/js).
Two offline peers insert into the same location. A third view imports the
changes in each order and must converge without losing or duplicating either
edit. Replay and snapshot reopen must preserve the same text.

Run on Fleet in a scratch directory: copy `verify.mjs` there, install the exact
`loro-crdt@1.13.3` with lifecycle scripts disabled, then run
`bun verify.mjs`. Success prints `LORO_TEXT_OK`. The fixture uses only synthetic
text and has no ID runtime dependency.

This does not evaluate tree moves, Yrs interoperability, Automerge conflict
history, performance, authority or remote replication. It is not an adoption
decision.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `loro-text` CRDT conflict experiment (`pkgs/id/experiments/loro-text`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
