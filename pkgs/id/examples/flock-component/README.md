# A typed component around the Roc flight guest

Run one steering policy from Node through the browser ABI and from Rust through
a typed component. The component embeds the original `flock.wasm` byte for byte.
The `flock-component-contract` crate is a non-default member of the `pkgs/id`
Cargo workspace (`pkgs/id/Cargo.toml` lists `examples/flock-component` under
`[workspace].members`, omitted from `default-members`), so it and its optional
`replay` feature (`wasmtime/cranelift`) stay outside default workspace builds
and the `id` CLI.

## Try the comparison

Use Linux x86-64, the ID Rust toolchain and the pinned tools in
[`pkgs/id`](../../nix-common.nix). From this directory run

```sh
nix develop ../../ --command cargo test --locked
bash ../flock-roc/verify.sh
bash build.sh
node reference.mjs
nix develop ../../ --command cargo run --locked --features replay --example replay
```

The normal [Roc tests](../flock-roc/README.md) first build both the native
and browser guests. [build.sh](build.sh) uses Zig, wasm-tools and Python 3
to build and validate `target/flight/flight.wasm`. The validated text is
`target/flight/composed.wat`. The wasm-tools 1.260 WIT printer cannot project
the two exported record types into a package. Use the original WIT as input.
The Node oracle then starts the browser ABI with an empty import object and
writes 1,024 steering rows. The Rust example compiles the component with
Wasmtime 49.0.7, supplies no imports and uses bindings generated from the
[checked-in WIT](wit/world.wit). An incompatible export fails instantiation.
The host compares every tick and all five steering fields with the Node result.

## Observation convention

`tick` names the desired steering row. A nonzero tick carries the observation
of **the preceding tick**. A fresh call starting at 32 restores migration at
31 before advancing. Tick zero requires an empty observation and reads the
initial row. Later calls in the same instance must continue in order. Switch
instances before rollover, a seek or a different flight.

The WIT record lacks occupied-cell and peak counts. This experiment supports
four synthetic distributions only.

| Population and same-cell pairs | Occupied cells | Largest cell |
| ------------------------------ | -------------: | -----------: |
| Empty                          |              0 |            0 |
| Dispersed, zero pairs          |     Population |            1 |
| Six birds and three pairs      |              4 |            3 |
| All birds in one cell          |              1 |   Population |

The six-bird fixture chooses the geometry from the [Roc example](../flock-roc/README.md).
Other geometries can have the same pair count. Never infer geometry from real
telemetry here. Extend the WIT with explicit counts before live use.

## Bounds and interpretation

- The host checks 1–256 contiguous records before lowering. `adapter.zig`
  verifies at `comptime` that `Input` is 32 bytes, `Output` is 24 bytes, and
  the canonical `Result` header (`{ tag: u32, ptr: usize, len: usize }`) is
  12 bytes on `wasm32`. At 256 ticks the adapter reserves 8,192 and 6,144 bytes
  respectively in private fixed buffers reused only after the synchronous lift
  completes.
- The Roc instance owns the live model and web allocations. `adapter.zig`
  binds 8 imports from [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md)
  (`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_restore`,
  `web_update`, `web_view`, and `web_out_len`), leaving `web_layout`,
  `web_records`, `web_wants` — governed by
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol) —
  `web_snapshot`, `web_error_ptr`, and `web_error_len` unused; a small internal
  bridge (`put`/`get`) copies command
  and view bytes across separate linear memories. No WASI or host I/O is
  exposed. The Rust store caps each memory at 16 MiB and replenishes one
  billion fuel units per call. A trap ends the session.
- The adapter checks the whole list before advancing. A rejected observation
  returns a WIT error. The browser ABI instead repeats the existing row.
  A malformed response traps. The example verifies refusal, reuse after
  refusal, a repeated tick and a forced fuel trap. After the trap, a new
  store replays two accepted inputs and continues for three more, comparing
  all five rows with the Node oracle. This uses a caller-held input prefix,
  not a durable checkpoint or automatic retry.
- The Node totals count command and view bytes. The component figures count
  record payloads per outer call. Inside the component, the adapter still
  performs the web calls for each tick. Both reports include cold startup
  and process high-water RSS on Linux. The timed Rust loop excludes the
  comparison, while Node includes string construction in its row collection.
  Different engines and JIT costs make these diagnostics unsuitable as a
  speed ranking. Use the original guest for regular flights.

[#22774](https://github.com/developing-today/code/issues/22774) tracks further
qualification, including another independent component consumer.

## Host ABI & Platform Contract

- **Bound Wasm guest ABI:** [`adapter.zig`](adapter.zig) wraps a `roc-web-wasm` guest conforming to [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md) (linear `memory` plus 14 `web_*` exports, `web_abi_version() -> 1`) inside the typed WIT world [`wit/world.wit`](wit/world.wit) (`id:flock/flight`), binding 8 imports (`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_restore`, `web_update`, `web_view`, `web_out_len`) and leaving `web_layout`, `web_records`, `web_wants`, `web_snapshot`, `web_error_ptr`, and `web_error_len` unused.
- **Capability boundary:** No WASI or host I/O is exposed; runtime `wants` capability negotiation for full hosts is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol).
- **Peer platform contracts:** Distinct from the 16-export [Plaza ABI v1](../roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`) and the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` workspace crates is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).

Related living workflow and handoff contracts: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts) and the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) (`r3` flat Drive patch-series handoff).
