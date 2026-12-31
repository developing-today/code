//! Additive contract tests for `id_core::hlc` (Refs #22897).

use id_core::hlc::{Admitted, Hlc, HlcClock, HlcError, Quarantine, admit};

const fn ts(physical_ms: u64, logical: u32) -> Hlc {
    Hlc {
        physical_ms,
        logical,
    }
}

#[test]
fn hlc_bytes_round_trip_and_preserve_lexicographic_order() {
    let samples = [
        ts(0, 0),
        ts(0, 1),
        ts(1, 0),
        ts(1_700_000_000_000, 0),
        ts(1_700_000_000_000, 7),
        ts(1_700_000_000_001, 0),
        ts(u64::MAX, u32::MAX),
    ];

    for pair in samples.windows(2) {
        let a = pair[0];
        let b = pair[1];
        assert!(a < b);
        assert!(a.to_bytes() < b.to_bytes());
        assert_eq!(Hlc::from_bytes(a.to_bytes()), a);
        assert_eq!(Hlc::from_bytes(b.to_bytes()), b);
    }
}

#[test]
fn hlc_clock_monotonicity_and_drift_refusal_leave_state_unchanged() -> Result<(), HlcError> {
    let mut clock = HlcClock::new(500);
    assert_eq!(clock.max_offset_ms(), 500);
    assert_eq!(clock.last(), ts(0, 0));

    let t1 = clock.now(1_000)?;
    assert_eq!(t1, ts(1_000, 0));
    let t2 = clock.now(900)?;
    assert_eq!(t2, ts(1_000, 1));

    // Exact boundary remote (now_ms + max_offset_ms) is accepted.
    assert!(clock.check(ts(1_500, 0), 1_000).is_ok());
    let t3 = clock.observe(ts(1_500, 2), 1_000)?;
    assert_eq!(t3, ts(1_500, 3));

    // Beyond max_offset_ms is refused without mutating clock.last().
    let before = clock.last();
    let drift_err = clock.observe(ts(2_100, 0), 1_500);
    assert!(matches!(
        drift_err,
        Err(HlcError::Drift(d)) if d.ahead_ms == 600 && d.max_offset_ms == 500
    ));
    assert_eq!(clock.last(), before);
    Ok(())
}

#[test]
fn quarantine_and_admit_hold_refuse_when_full_and_release_in_timestamp_order() {
    let mut clock = HlcClock::new(100);
    let mut quarantine: Quarantine<&'static str> = Quarantine::new(2);
    assert!(quarantine.is_empty());

    // In-bound event is accepted immediately.
    let a1 = admit(&mut clock, &mut quarantine, ts(150, 0), "in-bound", 100);
    assert_eq!(a1, Admitted::Accepted(ts(150, 1), "in-bound"));
    assert!(quarantine.is_empty());

    // Out-of-order future events beyond max_offset_ms are quarantined up to capacity.
    let q_later = admit(&mut clock, &mut quarantine, ts(400, 0), "later", 100);
    assert!(matches!(q_later, Admitted::Quarantined(d) if d.ahead_ms == 300));
    let q_sooner = admit(&mut clock, &mut quarantine, ts(300, 0), "sooner", 100);
    assert!(matches!(q_sooner, Admitted::Quarantined(d) if d.ahead_ms == 200));
    assert_eq!(quarantine.len(), 2);

    // Third future event overflows quarantine and is returned as Refused.
    let refused = admit(&mut clock, &mut quarantine, ts(350, 0), "overflow", 100);
    assert!(matches!(refused, Admitted::Refused(_, "overflow")));
    assert_eq!(quarantine.len(), 2);

    // At now_ms = 220, only ts(300, 0) is within the 100ms bound.
    let first_release = quarantine.release(&mut clock, 220);
    assert_eq!(first_release, vec![(ts(300, 0), "sooner")]);
    assert_eq!(quarantine.len(), 1);

    // At now_ms = 320, ts(400, 0) is released in order.
    let second_release = quarantine.release(&mut clock, 320);
    assert_eq!(second_release, vec![(ts(400, 0), "later")]);
    assert!(quarantine.is_empty());
}
