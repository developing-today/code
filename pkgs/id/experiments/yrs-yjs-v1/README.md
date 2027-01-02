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

## Verification harness (`verify.mjs`) & experiment boundary

- **Assertions exercised:** seeds `"Inbox\n"` in text key `"note"` on `Yjs.Doc`, replicates it to `Yrs.YDoc`, forks concurrent inserts `"From JS\n"` and `"From Rust\n"` at `prefix.length`, and checks `independent-edits`, `two-way-delta` (symmetric v1 binary update exchange), `duplicate-delivery` (re-applying both deltas is idempotent), and `cross-engine-reopen` (each engine reopens the converged text from the other engine's full update).
- **Success output:** prints `YRS_YJS_V1_OK` followed by JSON `{ "yjs": "13.6.27", "ywasm": "0.28.2", "cases": ["independent-edits", "two-way-delta", "duplicate-delivery", "cross-engine-reopen"], "text": ... }`.
- **Host ABI & capability boundary:** Standalone Node/Bun experiment with no `app.toml` manifest, no Plaza ABI v1 [`plaza_*`](../../examples/roc-world/ABI.md) exports (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), no Web Wasm ABI v1 [`web_*`](../../examples/roc-web-wasm/ABI.md) exports (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1` with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), no native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`), and no [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability declarations.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) + `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series exchange contract.
