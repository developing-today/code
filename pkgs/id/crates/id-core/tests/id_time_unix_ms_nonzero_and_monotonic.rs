#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::time::unix_ms;

#[test]
fn unix_ms_matches_system_time_in_milliseconds() {
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap());
    let sample = unix_ms();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap());

    // 2020-01-01T00:00:00Z in ms
    assert!(sample >= 1_577_836_800_000);
    assert!(sample >= before.saturating_sub(1_000));
    assert!(sample <= after.saturating_add(1_000));
}
