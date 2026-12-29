//! Regression tests for `id_core::hlc` covering big-endian byte-order
//! round-tripping, `HlcClock` drift bounds and state preservation on refusal,
//! `Quarantine` capacity/FIFO ordering, and `admit` outcomes (Refs #22897).

use id_core::hlc::{Admitted, Drift, Held, Hlc, HlcClock, HlcError, Quarantine, admit};

#[test]
fn hlc_bytes_round_trip_and_preserve_lexicographic_order() {
    let samples = [
        Hlc {
            physical_ms: 0,
            logical: 0,
        },
        Hlc {
            physical_ms: 0,
            logical: 1,
        },
        Hlc {
            physical_ms: 1,
            logical: 0,
        },
        Hlc {
            physical_ms: 1_000,
            logical: 42,
        },
        Hlc {
            physical_ms: 1_000,
            logical: u32::MAX,
        },
        Hlc {
            physical_ms: u64::MAX,
            logical: u32::MAX,
        },
    ];
    for window in samples.windows(2) {
        let a = window[0];
        let b = window[1];
        assert!(a < b);
        assert!(a.to_bytes() < b.to_bytes());
        assert_eq!(Hlc::from_bytes(a.to_bytes()), a);
        assert_eq!(Hlc::from_bytes(b.to_bytes()), b);
    }
}

#[test]
fn clock_enforces_exact_drift_bound_and_leaves_last_unchanged_on_refusal()
-> Result<(), Box<dyn std::error::Error>> {
    let mut clock = HlcClock::new(500);
    assert_eq!(clock.max_offset_ms(), 500);
    assert_eq!(clock.last(), Hlc::default());

    let t1 = clock.now(1_000)?;
    assert_eq!(
        t1,
        Hlc {
            physical_ms: 1_000,
            logical: 0
        }
    );
    let t2 = clock.now(1_000)?;
    assert_eq!(
        t2,
        Hlc {
            physical_ms: 1_000,
            logical: 1
        }
    );

    // Exactly at max_offset_ms (1_000 + 500 = 1_500) is accepted.
    let at_bound = Hlc {
        physical_ms: 1_500,
        logical: 3,
    };
    assert!(clock.check(at_bound, 1_000).is_ok());
    let observed = clock.observe(at_bound, 1_000)?;
    assert_eq!(
        observed,
        Hlc {
            physical_ms: 1_500,
            logical: 4
        }
    );

    // 1 ms beyond bound (1_501) is refused and does not mutate clock.last().
    let too_far = Hlc {
        physical_ms: 1_501,
        logical: 0,
    };
    let expected_drift = Drift {
        remote: too_far,
        local_ms: 1_000,
        ahead_ms: 501,
        max_offset_ms: 500,
    };
    assert_eq!(clock.check(too_far, 1_000), Err(expected_drift));
    assert_eq!(
        clock.observe(too_far, 1_000),
        Err(HlcError::Drift(expected_drift))
    );
    assert_eq!(clock.last(), observed);
    Ok(())
}

#[test]
fn quarantine_holds_refuses_when_full_and_releases_in_timestamp_order() {
    let mut clock = HlcClock::new(100);
    let mut quarantine = Quarantine::new(2);
    assert!(quarantine.is_empty());
    assert_eq!(quarantine.len(), 0);

    let r_late = Hlc {
        physical_ms: 500,
        logical: 0,
    };
    let r_mid = Hlc {
        physical_ms: 300,
        logical: 0,
    };
    let r_extra = Hlc {
        physical_ms: 400,
        logical: 0,
    };

    // Both r_late and r_mid exceed local=100 + 100 and are quarantined.
    assert!(matches!(
        admit(&mut clock, &mut quarantine, r_late, "late", 100),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, r_mid, "mid", 100),
        Admitted::Quarantined(_)
    ));
    assert_eq!(quarantine.len(), 2);

    // Third drifted envelope is refused back to caller because capacity == 2.
    let refused = admit(&mut clock, &mut quarantine, r_extra, "extra", 100);
    assert!(matches!(refused, Admitted::Refused(_, "extra")));
    assert_eq!(quarantine.hold(r_extra, "direct"), Held::Full("direct"));

    // At now=200, r_mid (300 <= 200+100) releases while r_late (500) stays held.
    let first_release = quarantine.release(&mut clock, 200);
    assert_eq!(first_release, vec![(r_mid, "mid")]);
    assert_eq!(quarantine.len(), 1);
    assert_eq!(
        clock.last(),
        Hlc {
            physical_ms: 300,
            logical: 1
        }
    );

    // At now=400, r_late (500 <= 400+100) releases and empties quarantine.
    let second_release = quarantine.release(&mut clock, 400);
    assert_eq!(second_release, vec![(r_late, "late")]);
    assert!(quarantine.is_empty());
    assert_eq!(
        clock.last(),
        Hlc {
            physical_ms: 500,
            logical: 1
        }
    );

    // Within-bound envelope is accepted directly without entering quarantine.
    let accepted = admit(
        &mut clock,
        &mut quarantine,
        Hlc {
            physical_ms: 550,
            logical: 2,
        },
        "now",
        500,
    );
    assert_eq!(
        accepted,
        Admitted::Accepted(
            Hlc {
                physical_ms: 550,
                logical: 3
            },
            "now"
        )
    );
}
