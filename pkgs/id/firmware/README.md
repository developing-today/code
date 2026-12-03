# id-firmware — ESP32 firmware skeleton (#5783 slice 2)

Host-buildable Rust skeleton of the ESP32 firmware from design #8001:
a closed-subset speaker against the #7976 `FakeBroker`, sharing the
workspace wire-bound crates (`id-caps` manifest + bounds, the
`id::device_bridge` broker/credential/topic contract) so the limits
are one definition, not two matching numbers.

- `src/device.rs` — the device: fail-closed connect, retained
  manifest, 1 Hz tick floor, bounded journal with exact reconnect
  gap, per-device jittered backoff, closed-subset guard (I-1).
- `src/target.rs` — ESP-IDF target configuration as data, separated
  from host-test support.
- `tests/conformance.rs` — the FakeDevice conformance suite, this
  slice's acceptance gate.

Verify: `cargo test -p id-firmware --features host-test`

No board-specific behaviour and no heap/radio/power claims; the
journal capacity is a conformance setting. Provisioning (slice 3),
OTA (slice 4), and field hardening (slice 5) are later slices.
