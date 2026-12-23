# id-firmware — ESP32 firmware skeleton (#5783 slice 2)

Host-buildable Rust skeleton of the ESP32 firmware from design #8001:
a closed-subset speaker against the #7976 `FakeBroker`, sharing the
workspace wire-bound crates (`id-caps` manifest + bounds, `id-wire`
`WireProfile::Thin` postcard-v1 codec, and the `id::device_bridge`
broker/credential/topic contract) so the limits are one definition,
not two matching numbers.

- `src/lib.rs` — library root re-exporting `FirmwareDevice`,
  `JitteredBackoff`, `ThinClient`, `DeviceManifest`, and
  `id::device_bridge` contract items.
- `src/device.rs` — the device: fail-closed connect, retained
  manifest, 1 Hz tick floor, bounded journal with exact reconnect
  gap, per-device jittered backoff, closed-subset guard (I-1).
- `src/target.rs` — ESP-IDF target configuration as data, separated
  from host-test support.
- `src/thin_profile.rs` — `WireProfile::Thin` postcard-v1 wire
  adapter (`encode_thin_frame`, `decode_thin_frame`, `ThinError`,
  re-exported `id_wire` constants/types) and `ThinClient`
  single-room MCU state machine enforcing `target::TICK_FLOOR_MS`
  (1,000 ms floor); standalone and not yet wired over embedded
  radio, serial, or live iroh transport (`S3.16`, `#27689`, `#28004`).
- `src/main.rs` — host-buildable placeholder entrypoint that prints
  the target posture and points to the conformance suite.
- `tests/conformance.rs` — the FakeDevice conformance suite, this
  slice's acceptance gate.

Verify: `cargo test -p id-firmware --features host-test`

No board-specific behaviour and no heap/radio/power claims; the
journal capacity is a conformance setting. Provisioning (slice 3),
OTA (slice 4), and field hardening (slice 5) are later slices.

## Provisioning integration checkpoint (#5783 slice 3)

Lane `oc-code-05`, task 27756, inspected base `8a5af01a39b`. This is an
integration-gap checkpoint, **not an implementation or acceptance claim**.
The closed #5884 and #5888 issues deliver design records, not reusable
setup/RecoverySet Rust implementations. No provisioning module is enabled.
The existing host conformance suite proves only the slice-2 bridge model.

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

Before firmware can consume #5884/#5888, a shared protocol implementation
outside `firmware/` must expose these operations (names below describe
requirements, not existing Rust symbols):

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
An implementation of these shared operations is outside task 27756's
firmware-only ownership; closing those design tickets did not implement it.
The executable prerequisite is [shared setup/RecoverySet implementation
#20411](https://github.com/developing-today/code/issues/20411), queued as task
**27759** in `repo-health-code-pilot` by lane `oc-code-05`. Firmware task
27756 resumes after that shared API meets its behavioral oracles; this
checkpoint does not mark either implementation complete.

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
