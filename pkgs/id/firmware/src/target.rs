//! ESP-IDF target configuration, kept as data separated from the
//! host-test support (design #8001 §1/§5).
//!
//! These constants describe the target build the skeleton is shaped
//! for — the ESP32-S3 reference board posture — without compiling any
//! target-specific behaviour into the host build and without making
//! measured claims: nothing here asserts heap, radio, or power figures
//! (slice 1 owns measurement; this slice owns the software shape).

/// Rust target triple for the ESP-IDF build of the reference board
/// family (ESP32-S3, Xtensa). The host build never uses this value; it
/// exists so the target configuration has exactly one home.
pub const ESP_IDF_TARGET: &str = "xtensa-esp32s3-espidf";

/// ESP-IDF framework the target build links. The skeleton itself does
/// not link it: host builds run the conformance suite, and the target
/// entry point is a separate, later wiring step.
pub const ESP_IDF_FRAMEWORK: &str = "esp-idf";

/// A/B image slot names for the OTA posture (design §3). Named here so
/// the partition layout and the firmware agree on one vocabulary; OTA
/// delivery itself is slice 4 and is not implemented in this skeleton.
pub const OTA_SLOTS: [&str; 2] = ["ota_0", "ota_1"];

/// The device may always ask for ticks slower than the 1 Hz floor,
/// never faster (design §4). This mirrors
/// `id::device_bridge::MIN_TIME_TICK_MS` as a target-side statement of
/// the same rule; the enforcement lives in
/// [`crate::device::FirmwareDevice::tick`].
pub const TICK_FLOOR_MS: u64 = 1_000;
