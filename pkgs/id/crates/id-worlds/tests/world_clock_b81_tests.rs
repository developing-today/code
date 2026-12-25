#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{Clock, ManualClock, SystemClock};

#[test]
fn manual_clock_starts_at_epoch_and_advances_deterministically() {
    let clock = ManualClock::new(1_700_000_000_000);
    assert_eq!(clock.now_ms(), 1_700_000_000_000);
    let t0 = clock.now_instant();

    clock.advance(2_500);
    assert_eq!(clock.now_ms(), 1_700_000_002_500);
    let t1 = clock.now_instant();
    assert!(t1 >= t0);
}

#[test]
fn system_clock_reports_positive_unix_ms() {
    let sys = SystemClock;
    assert!(sys.now_ms() > 0);
}
