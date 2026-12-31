# id-hw-shell

ESP32-class hardware shell spike for `id` — more-shells v1 slice 3
(developing-today/code#10929; design
`doc/2026-11-10T20-40-00Z_design_more_shells_v1`, §3).

The shell speaks the F13.1 shell contract
(`pkgs/id/contract/shell-contract.v1.json`) in the subset the
design says survives at this device size:

- **presence** — who/what is in the world, folded from the
  journal's system joined/left events;
- **journal-head state in compressed form** — the newest durable
  sequence, and nothing else about the journal;
- **confirm/act** — answering a presented form choice with a
  `form_result` frame (submit/cancel, choice selections, yes/no
  confirmations).

Excluded by name (see `capability_statement()` in `src/lib.rs`,
which the tests pin to the contract file and to the code):
rich rendering, free text entry, world hosting, provider offers.
Posture is wake-on-journal-head: no live session is held; resume
joins with `after`, and a non-contiguous replay marks the shell
diverged and discards folded presence until a fresh snapshot.

The crate is transport-free — pure frame builders, a session fold,
and the thin-device wire profile — so a device build pairs it with
its own iroh (or paired-node) transport.

## Modules

- `src/lib.rs`: the F13.1 shell contract adapter (`HwShell`,
  `HwUpdate`, `HwError`, `PresentedChoice`, `SelectableField`, and
  `capability_statement()`).
- `src/thin_profile.rs` (`pub mod thin_profile`, `S3.16`, #27689,
  #28004): `WireProfile::Thin` postcard-v1 wire adapter and
  single-room client state machine (`ThinError`, `ThinClient`,
  `encode_thin_frame`, `decode_thin_frame`, plus `id_wire`
  re-exports). All thin wire types, constants, validation, varint
  helpers, and postcard-v1 encoding/decoding live in the
  `#![no_std]` + `alloc` `id-wire` leaf crate (1 KiB
  `THIN_MAX_FRAME_BYTES`, 768-byte `THIN_MAX_DISPLAY_STRIP_BYTES`,
  9,600-byte `ESP32_MAX_FRAME_RAM_STRIP_BYTES`, 32
  `THIN_MAX_PRESENCE_ITEMS`, and `FrameV1` TLV keys
  `0x0020`–`0x0023`), shared by `id-hw-shell`, `id-sync`, and
  `id-firmware` without pulling `tokio`, `iroh`, or `reqwest`. This
  client wrapper itself uses `std` and is not yet wired to an
  embedded radio, serial, or live iroh transport.

## Tests

- unit tests in `src/lib.rs`: the capability statement against
  the contract and the builders, the presence/head fold, resume
  divergence, and the confirm/refusal rules;
- unit tests in `src/thin_profile.rs`: pinned golden hex vectors
  matching `id_sync::thin_codec`, frame/RAM bounds, and client
  state-machine transitions;
- `tests/hw_shell_contract.rs`: contract check on `CONTRACT_NAME`,
  `CONTRACT_VERSION`, `capability_statement()`, initial `HwShell`
  state, and `join_frame()` / `resume_frame()` behavior;
- `tests/capability_error_0329z.rs`: capability statement frame and
  named-exclusion pins plus `HwError` classification/formatting
  invariants;
- `tests/hw_shell_contract_1142z.rs`: capability-statement frame and
  exclusion pins (`join`/`form_result`, empty `providers_declared`,
  the four named exclusions) and `HwError::is_exclusion()` checks;
- `tests/hw_shell_contract_fold_0829z.rs`: contract capability
  statement (`CONTRACT_NAME`, `CONTRACT_VERSION`), initial `HwShell`
  state, `join_frame()` / `resume_frame()` framing, and pure host-frame
  folding invariants;
- `tests/hw_shell_parity_0243z.rs` (#10929, #27689, #28004):
  `WireProfile::Thin` single-room occupancy, atomic presence-delta
  rollback, and display-strip budget parity checks;
- `tests/hw_shell_parity_1245z.rs` (#10929): wake/join/fold
  lifecycle, confirm-without-choice refusal, and free-text exclusion
  parity checks;
- `tests/hw_shell_parity_1530z.rs`: capability-statement exclusion
  parity, `HwError` classification, and `ThinClient` initial-state
  parity checks;
- `tests/hw_thin_profile_1105z.rs` (`S3.16`): `ThinClient` initial
  state, single-room subscribe/unsubscribe frame round-trips, and
  guard errors (`AlreadySubscribed`, `WrongRoom`, invalid room IDs);
- `tests/hw_thin_profile_20261229_1741z.rs` (`S3.16`, #27689, #28004,
  #10929): `ThinClient` single-room MCU client state-machine and
  postcard-v1 thin wire codec contract checks;
- `tests/live_wake.rs`: the behavioral check against a
  self-hosted world (in-process host): wake → presence + journal
  head → presented choice → confirm → the program records the
  result;
- `tests/suite_session.rs` (#10931): pins the crate's
  `capability_statement()` and `HwShell` frames to
  `contract/shell-suite.v1.json` and the committed
  `contract/sessions/hardware.jsonl` conformance session;
- `tests/thin_profile_0440z.rs` (`S3.16`, #27689): `ThinClient`
  `ConfirmAct` correlation guards and inbound `apply_frame`
  snapshot/presence/journal-head state-machine folding;
- `tests/thin_profile_1622z.rs` (`S3.16`, #27689): `ThinClient`
  single-room occupancy, clean unsubscribe, and canonical
  postcard-v1 thin wire bounds;
- `tests/thin_profile_20261231_1623z.rs` (#27689, #28004):
  `WireProfile::Thin` single-room occupancy, monotonic epoch/
  sequence enforcement, presence cap, and per-frame display-strip
  RAM budget checks;
- `tests/thin_profile_parity_1835z.rs` (#10929, #27689, #28004):
  `WireProfile::Thin` codec bounds and `ThinClient` single-room
  occupancy, unsubscribe reset, and monotonic epoch/head parity.

Run from the repository root with the pinned `pkgs/id` dev shell:

```sh
nix develop ./pkgs/id --command cargo test --manifest-path pkgs/id/Cargo.toml -p id-hw-shell
```

## Host ABI & Capability Boundary

- **Transport-free Rust shell crate:** [`Cargo.toml`](./Cargo.toml) declares a workspace member (excluded from default members) with no `app.toml` manifest and no direct embedded transport or Roc host runtime.
- **Host ABI boundary:** Roc world host entrypoints and ABI rules are specified in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md); `id-hw-shell` speaks the F13.1 shell contract and `WireProfile::Thin` postcard-v1 frames via `id-wire`.
- **Capability & wants protocol:** App capability negotiation (`wants`) is governed by [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../id-caps/WANTS_PROTOCOL.md) on host applications; this crate advertises its fixed F13.1 capability statement (`capability_statement()` in [`src/lib.rs`](./src/lib.rs)) with empty `providers_declared`.
- **Living Roc platform ABI contracts:** Plaza ABI v1 ([`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), [`sandbox.rs`](../id-worlds/src/sandbox.rs)) exports 16 `plaza_*` symbols + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`); Web Wasm ABI v1 ([`ABI.md`](../../examples/roc-web-wasm/ABI.md), [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig)) exports 14 `web_*` symbols (`web_abi_version() -> 1`) + the same 8 `roc_*` callbacks; native `x64musl` [`roc-stdio`](../../examples/roc-stdio/platform.roc) exports 3 callbacks (`roc_init`, `roc_update`, `roc_view`).

## Nightly CI schedule

`pkgs/id/crates/id-hw-shell` is a `pkgs/id` workspace member exercised by
[`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
on the nightly `41 8 * * *` (`08:41 UTC`) schedule and `workflow_dispatch`
(`5–60 min` timeout per job). This schedule is inventoried in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under Surface 4. Producer patch series targeting this crate follow the flat `r3` contract in [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
