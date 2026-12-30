#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::time::unix_ms;

#[test]
fn unix_ms_returns_positive_modern_timestamp_and_is_non_decreasing() {
    let t1 = unix_ms();
    let t2 = unix_ms();
    // 2020-01-01T00:00:00Z in milliseconds
    assert!(t1 > 1_577_836_800_000);
    assert!(t2 >= t1);
}
