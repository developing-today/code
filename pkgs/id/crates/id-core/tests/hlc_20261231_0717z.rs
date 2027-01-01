#![forbid(unsafe_code)]
//! Integration contract tests for `id_core::hlc` (#22897).
//!
//! Refs #22897

use id_core::hlc::{Admitted, Drift, Held, Hlc, HlcClock, HlcError, Quarantine, admit};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const fn hlc(physical_ms: u64, logical: u32) -> Hlc {
    Hlc {
        physical_ms,
        logical,
    }
}

#[test]
fn hlc_bytes_roundtrip_preserves_lexicographic_order() {
    let samples = [
        hlc(0, 0),
        hlc(0, 1),
        hlc(1, 0),
        hlc(1_000, 42),
        hlc(1_000, 43),
        hlc(u64::MAX, u32::MAX),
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
fn clock_now_is_monotone_across_wall_clock_regressions() -> TestResult {
    let mut clock = HlcClock::new(500);
    assert_eq!(clock.max_offset_ms(), 500);
    assert_eq!(clock.last(), hlc(0, 0));

    let t1 = clock.now(1_000)?;
    assert_eq!(t1, hlc(1_000, 0));
    let t2 = clock.now(1_000)?;
    assert_eq!(t2, hlc(1_000, 1));
    let t3 = clock.now(950)?;
    assert_eq!(t3, hlc(1_000, 2));
    let t4 = clock.now(1_005)?;
    assert_eq!(t4, hlc(1_005, 0));
    assert_eq!(clock.last(), t4);
    Ok(())
}

#[test]
fn clock_observe_handles_all_branches_and_rejects_excessive_drift() -> TestResult {
    let mut clock = HlcClock::new(200);
    clock.now(1_000)?;

    // Remote physical wins (within drift bound).
    let r1 = clock.observe(hlc(1_150, 5), 1_000)?;
    assert_eq!(r1, hlc(1_150, 6));

    // Equal physical with local and remote -> max(logical) + 1.
    let r2 = clock.observe(hlc(1_150, 10), 1_100)?;
    assert_eq!(r2, hlc(1_150, 11));

    // Local physical wins -> local.logical + 1.
    let r3 = clock.observe(hlc(1_050, 99), 1_100)?;
    assert_eq!(r3, hlc(1_150, 12));

    // Wall clock strictly ahead of both -> logical resets to 0.
    let r4 = clock.observe(hlc(1_100, 7), 1_300)?;
    assert_eq!(r4, hlc(1_300, 0));

    // Remote too far ahead -> Drift error and clock state unchanged.
    let before = clock.last();
    let too_far = hlc(1_600, 0);
    let err = clock.observe(too_far, 1_300);
    assert_eq!(
        err,
        Err(HlcError::Drift(Drift {
            remote: too_far,
            local_ms: 1_300,
            ahead_ms: 300,
            max_offset_ms: 200,
        }))
    );
    assert_eq!(clock.last(), before);
    Ok(())
}

#[test]
fn quarantine_and_admit_hold_refuse_and_release_in_timestamp_order() -> TestResult {
    let mut clock = HlcClock::new(100);
    let mut quarantine = Quarantine::new(2);
    assert!(quarantine.is_empty());
    assert_eq!(quarantine.len(), 0);

    // Within bound -> accepted directly.
    let direct = admit(&mut clock, &mut quarantine, hlc(1_050, 1), "ok", 1_000);
    assert_eq!(direct, Admitted::Accepted(hlc(1_050, 2), "ok"));
    assert!(quarantine.is_empty());

    // Two drifted envelopes held out of arrival order.
    let q_later = admit(&mut clock, &mut quarantine, hlc(1_500, 0), "later", 1_000);
    assert!(matches!(q_later, Admitted::Quarantined(_)));
    let q_earlier = admit(&mut clock, &mut quarantine, hlc(1_300, 2), "earlier", 1_000);
    assert!(matches!(q_earlier, Admitted::Quarantined(_)));
    assert_eq!(quarantine.len(), 2);

    // Third drifted envelope hits capacity and is handed back.
    let refused = admit(
        &mut clock,
        &mut quarantine,
        hlc(1_400, 0),
        "overflow",
        1_000,
    );
    assert!(matches!(refused, Admitted::Refused(_, "overflow")));
    assert_eq!(quarantine.hold(hlc(1_400, 0), "full"), Held::Full("full"));

    // At 1_200 ms, only 1_300 is within the 100 ms bound.
    let released_1 = quarantine.release(&mut clock, 1_200);
    assert_eq!(released_1, vec![(hlc(1_300, 2), "earlier")]);
    assert_eq!(quarantine.len(), 1);

    // At 1_450 ms, 1_500 is within the 100 ms bound and releases.
    let released_2 = quarantine.release(&mut clock, 1_450);
    assert_eq!(released_2, vec![(hlc(1_500, 0), "later")]);
    assert!(quarantine.is_empty());
    Ok(())
}
