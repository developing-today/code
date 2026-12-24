//! ESP32 firmware skeleton for `id` (#5783, implementation slice 2 of
//! design #8001).
//!
//! The skeleton is the device-side speaker of the #2343 closed subset
//! against the #7976 in-memory [`FakeBroker`]: it connects fail-closed,
//! publishes its retained manifest on connect, enforces the 1 Hz
//! `time.tick` floor, journals locally in a bounded store-and-forward
//! ring that surfaces an exact gap range on reconnect, and reconnects
//! with capped exponential backoff jittered by a per-device seed
//! (design §4: a fleet-wide power event must not become a synchronized
//! reconnect hammer).
//!
//! It shares the workspace wire-bound crates — the manifest type and
//! the 64 KiB / 8 KiB bounds come from `id_caps::world_caps`, and the
//! broker, credential, and topic contract come from
//! `id::device_bridge` — so the limits are one definition the device
//! and the bridge both compile, never two matching numbers (design §5).
//!
//! This is a skeleton, not shipping firmware: no board-specific
//! behaviour, no identity provisioning ceremony, no OTA, and no claims
//! about measured heap, radio, or power. The ESP-IDF target
//! configuration is data in [`target`], separated from the host-test
//! support so neither build flavour picks up the other's settings.
//! The acceptance gate is the FakeDevice conformance suite in
//! `tests/conformance.rs`, run as
//! `cargo test -p id-firmware --features host-test`.

pub mod device;
pub mod target;
pub mod thin_profile;

pub use device::{FirmwareDevice, JitteredBackoff};
pub use id::device_bridge::{
    Authenticator, BrokerError, Credential, FakeBroker, MIN_TIME_TICK_MS, PROTOCOL_VERSION,
    RECONNECT_CAP_MS, backoff_delay_ms, topics,
};
pub use id_caps::world_caps::DeviceManifest;
pub use thin_profile::ThinClient;
