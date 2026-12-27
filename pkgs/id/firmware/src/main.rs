//! Firmware entry point.
//!
//! On the ESP-IDF target this is where the esp-idf `main` would bring
//! up the radio, connect [`id_firmware::FirmwareDevice`] to the real
//! transport, and enter the tick loop; that wiring lands with the
//! target build, not with this host-buildable skeleton. On host builds
//! the binary only states that posture — the behaviour lives in the
//! library and is exercised by the conformance suite
//! (`cargo test -p id-firmware --features host-test`).

fn main() {
    println!(
        "id-firmware skeleton ({}): host build — run the conformance suite with \
         `cargo test -p id-firmware --features host-test`",
        id_firmware::target::ESP_IDF_TARGET
    );
}
