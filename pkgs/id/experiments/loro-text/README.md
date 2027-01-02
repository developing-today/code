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

## Verification harness (`verify.mjs`) & experiment boundary

- **Assertions exercised:** seeds `"Inbox\n"` in text container `"note"` on peer `"1"`, forks concurrent inserts `"Alpha\n"` (peer `"2"`) and `"Beta\n"` (peer `"3"`) at offset `baseText.length`, and checks `opposite-delivery-order` (`[alice, bob]` vs `[bob, alice]` convergence without loss or duplication), `duplicate-delivery` (re-importing both updates is idempotent), and `snapshot-reopen` (`LoroDoc.fromSnapshot` preserves the exact visible text).
- **Success output:** prints `LORO_TEXT_OK` followed by JSON `{ "version": "1.13.3", "cases": ["opposite-delivery-order", "duplicate-delivery", "snapshot-reopen"], "visibleText": ... }`.
- **Host ABI & capability boundary:** Standalone Node/Bun experiment with no `app.toml` manifest, no Plaza ABI v1 [`plaza_*`](../../examples/roc-world/ABI.md) exports (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), no Web Wasm ABI v1 [`web_*`](../../examples/roc-web-wasm/ABI.md) exports (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1` with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), no native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`), and no [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability declarations.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `loro-text` CRDT conflict experiment (`pkgs/id/experiments/loro-text`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts)
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) (flat `r3` Drive exchange contract)
