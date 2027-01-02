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

## Verification harness (`verify.mjs`) & experiment boundary

- **Assertions exercised:** creates tree `"outline"` with `root`, `left`, and `right` on peer `"1"`, forks concurrent cycle-creating moves `left -> right` (peer `"2"`) and `right -> left` (peer `"3"`), and verifies `concurrent-cycle-attempt` (acyclic rooted chain retaining all three node IDs and labels), `opposite-delivery-order`, `duplicate-delivery`, and `snapshot-reopen`.
- **Success output:** prints `LORO_TREE_OK` followed by JSON `{ "version": "1.13.3", "cases": ["concurrent-cycle-attempt", "opposite-delivery-order", "duplicate-delivery", "snapshot-reopen"], "nodes": [...] }`.
- **Host ABI & capability boundary:** Standalone Node/Bun experiment with no `app.toml` manifest, no Plaza ABI v1 [`plaza_*`](../../examples/roc-world/ABI.md) exports (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), no Web Wasm ABI v1 [`web_*`](../../examples/roc-web-wasm/ABI.md) exports (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1` with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), no native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`), and no [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability declarations.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (`07:17 UTC`) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (`08:41 UTC`) + `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md): flat `r3` Drive patch-series exchange contract.
