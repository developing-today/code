# Parser conformance corpus

Each case is a pair of files: `<name>.id` is semantic source and
`<name>.golden` is its normalized parser IR. Checked-in parser cases in this
directory are `basic`, `conditional`, and `raw-region`, verified by
`tests/parser_corpus.rs` under `cargo test -p id-render`. Add cases rather than
changing existing ones; re-bless a golden only alongside an intentional
parser-contract change and its rationale.

Parser snapshots are supplemented by `../coverage/` (verified by
`tests/coverage_corpus.rs`):

- `../coverage/vocabulary-elements.id` gates a case for every element in
  `vocabulary::REGISTRY`.
- `../coverage/assertion-roles.txt` gates every settled #5850 assertion role
  in `web_table::ROLE_ROWS` (including `density` `comfortable`/`compact` and
  `gap`/`pad` `space-0`..`space-8`) and `native_table::ROLE_ROWS` (including
  `gap`/`pad` `space-0`..`space-8`), lowered across `web` and all
  `native_table::PLATFORMS` (`mac`, `windows`, `gnome`), alongside
  element-lowering checks (`note`, `panel`, `code`/`pre`, `divider`/`status-bar`,
  `split`, `preference`, and `embed-slot`).

Cross-target lowering snapshots live in `../target-goldens/` (verified by
`tests/target_corpus.rs`), which lowers `basic.id` across three targets —
`web` (`basic.web.golden`), `mac` (`basic.mac.golden`), and `gui`
(`basic.gui.golden`) — exercising each web/native/gui mapping and explicit
platform-default marker.

## Scheduled verification & fleet registry

- **Workspace test workflow:** [`.github/workflows/id-check.yml`](../../../../../../../.github/workflows/id-check.yml) runs on a daily `41 8 * * *` (`08:41 UTC`) schedule and `workflow_dispatch` (`5–60 min` per-job timeouts running the `pkgs/id` workspace test suite, including `id-render` conformance tests).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../../doc/fleet-schedule-registry.md).

## Host ABI & Platform Contract

`id-render` lowers semantic UI IR produced by Roc guest views (`roc_view` / `roc_layout`) across the living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../../../../examples/roc-world/ABI.md), [`host.zig`](../../../../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../../../id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../../../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../../../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../../../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../../../id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../../../examples/roc-world/ABI.md#capability-protocol).
