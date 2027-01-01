# Budget for optimized Roc Wasm

The opt-in gate measures the final raw Wasm bytes **after** `wasm-opt`,
strip and full Wasm validation. It does not measure gzip, HTML, assets
or load time. It checks the artifact header, not its internal validity.

From `pkgs/id` on a Fleet runner with the pinned tools:

```sh
bash apps/asteroids/web/build.sh &&
  python3 -B scripts/roc_wasm_budget.py apps/asteroids/web/asteroids-web.wasm --app asteroids/web
```

The default (`--limit-bytes`, default `400000`) means strictly less than
**400,000 bytes** (400 decimal KB); 400,000 itself fails. The result names the
app, observed bytes and ceiling, or emits machine-readable JSON metrics
(`app`, `size_bytes`, `limit_bytes`, `headroom_bytes`, `within_budget`, plus
`override_reason` when raised) with `--json`. A smaller `--limit-bytes` value
(any positive whole number above the 8-byte Wasm header) needs no reason. A
ceiling above `400000` must be paired with a nonempty `--override-reason` based
on the measured build and why it cannot meet the normal bound. No overrides are
set here. Exit 1 means budget failure; exit 2 means the size could not be
checked or the arguments were invalid. This helper does not replace outputs or
enable any build or deployment by default.

## Measure a named batch

After building and validating each artifact on Fleet, produce one JSON report:

```sh
python3 -B scripts/roc_wasm_budget_report.py \
  --item asteroids/web apps/asteroids/web/asteroids-web.wasm \
  --item backgammon/web apps/backgammon/web/backgammon-web.wasm
```

The report includes exactly the requested app/surface pairs (each matching
`[a-z0-9][a-z0-9-]{0,79}/(?:web|program)`, with duplicates rejected as exit 2),
in sorted order. It is not a complete app census or proof the artifacts came
from a particular revision; save it with the exact Fleet run. The ceiling
defaults to an exclusive `400000` bytes and can be changed with
`--exclusive-limit-bytes <N>` (any positive integer); pass `--summary` to
include aggregate `total`, `within`, `over`, `unmeasurable`, and `total_bytes`
counts in the schema-1 JSON output. Every input gets a row even if another
input fails. Exit 0 means all requested artifacts fit, 1 means at least one is
at or above the ceiling, and 2 means invalid arguments or at least one
unmeasurable artifact.

## Plaza, Web Wasm, and Stdio ABI Cross-References

The Wasm size budget measures stripped guest artifacts compiled against the pinned Roc platform ABI shims:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
- **ABI version & capability governance:** `roc-world` exports `plaza_abi_version() -> 1` plus paired profile getters (`plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`), `roc-web-wasm` exports `web_abi_version() -> 1`, both expose 8 `roc_*` callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), and runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
