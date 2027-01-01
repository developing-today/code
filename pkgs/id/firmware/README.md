# id-firmware — ESP32 firmware skeleton (#5783 slice 2)

Host-buildable Rust skeleton of the ESP32 firmware from design #8001:
a closed-subset speaker against the #7976 `FakeBroker`, sharing the
workspace wire-bound crates (`id-caps` manifest + bounds, the
`id::device_bridge` broker/credential/topic contract) so the limits
are one definition, not two matching numbers.

- `src/device.rs` — the device: fail-closed connect, retained
  manifest, 1 Hz tick floor, bounded journal with exact reconnect
  gap, per-device jittered backoff, closed-subset guard (I-1).
- `src/target.rs` — ESP-IDF target configuration as data
  (`ESP_IDF_TARGET = "xtensa-esp32s3-espidf"`, `ESP_IDF_FRAMEWORK = "esp-idf"`,
  `OTA_SLOTS = ["ota_0", "ota_1"]`, `TICK_FLOOR_MS = 1_000`), separated from
  host-test support.
- `src/thin_profile.rs` — pure-Rust `WireProfile::Thin` postcard-v1
  wire codec and `TICK_FLOOR_MS`-aware single-room `ThinClient`
  (`S3.16`, `#27689`), verified against pinned golden hex vectors and
  re-exported from `src/lib.rs` (standalone `std` helper; not yet
  wired over an embedded radio, serial, or live iroh transport).
- `src/main.rs` — host-build stub printing `target::ESP_IDF_TARGET`
  and directing callers to the conformance suite.
- `tests/conformance.rs` — the FakeDevice conformance suite, this
  slice's acceptance gate.

Verify: `cargo test -p id-firmware --features host-test` (workspace member
excluded from default members; `edition = "2024"`, `rust-version = "1.96"` in
[`Cargo.toml`](Cargo.toml)).

No board-specific behaviour and no heap/radio/power claims; the
journal capacity is a conformance setting. Provisioning (slice 3),
OTA (slice 4), and field hardening (slice 5) are later slices.

## Provisioning integration checkpoint (#5783 slice 3)

This is an integration-gap checkpoint, **not an implementation or acceptance
claim**. No provisioning module is enabled inside `id-firmware` yet; the
existing host conformance suite proves only the slice-2 bridge model (plus
the standalone `thin_profile` codec/client unit tests).

The shared `#20411` protocol primitives have since landed in `id-core`
([`id-core::setup_statement`](../crates/id-core/src/setup_statement.rs) and
[`id-core::recovery_codes`](../crates/id-core/src/recovery_codes.rs)),
exposing `SETUP_DOMAIN` (`b"id-setup-v1"`), `RECOVERY_SET_DOMAIN`
(`b"id-recovery-set/v1\0"`), `SetupStatement`, `SignedSetupStatement`,
`RecoverySet`, `SignedRecoverySet`, `GenesisArtefacts`, `verify_setup`, and
`GenesisIndex`. Firmware-side ceremony wiring, same-key ordered resume,
publication confirmation, and host oracles remain unimplemented in
`firmware/`.

### Existing primitives and the missing shared seam

- [`id-store::store::load_or_create_keypair`](../crates/id-store/src/store.rs)
  provides random `iroh::SecretKey` generation and no-overwrite private-file
  persistence. It resumes an existing key; it does not perform a ceremony.
  Its custody implementation is Unix-only, not hardware key storage or a
  hardware entropy/secure-erasure guarantee.
- [`id-core::canonical_cbor`](../crates/id-core/src/canonical_cbor.rs)
  provides canonical encoding primitives, not a setup or RecoverySet schema.
- [`id::device_bridge::Credential`](../src/device_bridge.rs) is an out-of-band
  `(device_id, token)` transport credential. `Authenticator::provision` simply
  registers it; neither proves genesis, recovery publication, or owner/ceiling
  binding. Login-binding and guardian-recovery APIs are different protocols
  and must not be relabelled as this ceremony.

To consume #5884/#5888 without inventing firmware-local crypto or wire
envelopes, `id-firmware` must build on the shared `id-core` primitives
(`id-core::setup_statement` and `id-core::recovery_codes`) for these three
responsibilities:

1. Construct and verify the signed `SetupStatement` with the specified
   `id-setup-v1` domains, genesis marker, identity and generation-1 RecoverySet
   hash. Use the shared canonical representation, cross-implementation hash
   agreement and #5888's published derivation vector, not a firmware-local
   envelope.
2. Construct, canonically encode, sign and verify the ten-slot `RecoverySet`,
   including its identity/generation linkage and the #5888 derivation vector.
   Recovery-code generation and transcription proof belong to that shared
   ceremony; firmware must not invent a KDF or recovery mechanism.
3. Resume the same-key ordered ceremony and expose publication confirmation
   separately from signature validity. No `Created` before RecoverySet
   publication, and no `Enrolled` before the subsequent owner/ceiling binding
   is verified and its required publication succeeds. An adapter accepting a
   caller-supplied `verified: bool` would not supply the missing verification.

The normative contracts are [#5884 §§4–8](../../../doc/2026-11-08T23-17-06Z_design_id_setup_ceremony/2026-11-08T23-17-06Z_design_id_setup_ceremony.md)
and [#5888 §§3, 9](../../../doc/2026-11-08T10-03-00Z_design_id_recovery_codes/2026-11-08T10-03-00Z_design_id_recovery_codes.md).
The shared setup/RecoverySet primitives from [#20411](https://github.com/developing-today/code/issues/20411)
now live in `id-core::setup_statement` and `id-core::recovery_codes`; wiring
them into `id-firmware` with ordered publication/enrollment state and host
oracles remains open, and this checkpoint does not mark firmware provisioning
complete.

### Resume and acceptance boundary

Once that shared seam exists, begin with a failing host oracle named after
[platform design §2](../../../doc/2026-11-09_design_id5783.md), #5884's
publish-before-created ordering, #5888's RecoverySet shape and derivation
rules, and the shared canonical encoding required by #5884.
Inject storage/entropy/publication failures without substituting a fake
verifier for the shared protocol. Test malformed/substituted/tampered inputs,
interrupted publication and same-key resume. Model reset/interruption
sequences: destroy device key state **and** journal state before any new
ceremony, use a distinct identity, and refuse previous credentials. Keep
production entropy separate from deterministic host fixtures, and assert
public artifacts contain neither device nor owner secrets. Then run
`cd pkgs/id && cargo test -p id-firmware --features host-test` remotely via
Fleet and retain red/green logs. No red or green provisioning result is
claimed by this checkpoint; a missing-symbol compile failure is not an oracle.

A reset is device-identity destruction, not owner recovery. A stolen device
may know its own key, bounded cached grants and journal (and network
credentials), never the owner's private key. Host tests cannot establish
hardware RNG quality, flash-slot erasure, or physical custody guarantees.

## Scheduled CI Coverage

Host-side `id-firmware` conformance (`cargo test --locked -p id-firmware
--features host-test --test conformance`, `working-directory: pkgs/id`,
`CARGO_PROFILE_TEST_DEBUG: "0"`) is defined in the `firmware-host` job
(`ubuntu-24.04`, `timeout-minutes: 45`) of
[`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml)
(`id`, scheduled daily at `41 8 * * *` — 08:41 UTC, plus `workflow_dispatch`,
with `5`–`60` minute per-job timeouts; catalogued in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md),
and governed for producer patch exchanges by
[`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md)).
To keep nightly runner costs bounded, the `firmware-host` job is gated to
`github.event_name == 'workflow_dispatch'`.

## Host ABI & Platform Contract

`id-firmware` shares the `id-caps` manifest and wire-bound contracts with `pkgs/id` hosts that execute Roc guests against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
