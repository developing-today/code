# Regression cases

Each `<area>.txt` file here is replayed on every test run by
[`tests/regression_replay.rs`](../regression_replay.rs). A fuzz or property
failure is minimized and added here, so a fixed bug cannot return unnoticed.
Testing layers are described in the
[testing reference](../../../../doc/2026-03-29T00-00-00Z_reference_testing_architecture/2026-03-29T00-00-00Z_reference_testing_architecture.md).

## Format

One case per line, three fields separated by TAB characters:

```text
area<TAB>input<TAB>expected
```

- `area` must match the file name: `tuple.txt` holds `tuple` cases.
- `input` uses the area's syntax. For `tuple` it is two elements separated by one
  space. Each element is `s:<escaped>` (a UTF-8 string) or `b:<escaped>` (a byte
  string). For `chainext` it is one `b:<escaped>` element: the bytes given to the
  event decoder in `crates/id-store/src/chain.rs`. For `ingest` it is one or more `b:<escaped>`
  elements separated by spaces: the events of one delivery. In
  [`tests/common/ingest.rs`](../common/ingest.rs), `check_order_independence` delivers
  each event twice in a row across three orders (given, reversed, and rotated left by
  `len / 2`), each bounded by `DELIVERY_LIMIT` (`20s`), verifies `EventStore`
  invariants, and requires identical canonical state (`chains`, `proofs`, `applied`).
- `expected` is `ok`: the property must hold for that input (any other value is
  rejected by `replay_case`).
- Trailing `\r` is trimmed; blank lines and lines starting with `#` are skipped.

Escapes (`unescape` in [`tests/common/mod.rs`](../common/mod.rs)): `\\` is a
backslash, `\0` is NUL, `\t`, `\n`, `\r`, and `\xHH` is any byte (exactly two
hex digits). A space inside an element must be written `\x20`; raw spaces and raw
ASCII control characters are rejected. Other characters stand for themselves.

## Adding a case from a failing fuzz run

1. Find the minimal failing input in the failure message. The fixed-seed fuzz
   test ends with `Fail(<reason>, (<first>, <second>))`. Proptest's own
   failures print the same tuple.
2. Spell each element with its tag and escapes. `Text("a\0b")` becomes
   `s:a\0b`, and `Bytes([0, 255])` becomes `b:\0\xff`.
3. Append one TAB-separated line, for example
   `tuple<TAB>s:a\0b s:a<TAB>ok`.
4. Check that the new line fails before the fix and passes after it. Commit it
   with the fix.
5. Add the neighbouring cases too (the same values with one more `\0`, the
   other type tag, or a shared prefix). A regression test has to cover the whole
   class of error, not only the instance that was found.

Do not remove a line when its bug is fixed. The list only grows.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (07:17 UTC) plus manual `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [`id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (08:41 UTC) plus manual `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md): flat `r3` Drive patch-series publication and verification contract.

## Host ABI & Platform Contract

Regression fixtures guard core storage, decoding, and ingest invariants underneath the three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
