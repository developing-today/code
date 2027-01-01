//! Offline-replay verification and adversarial threat-model tests for `id_core::hlc`.
//!
//! Refs #22897, Refs #3447

use id_core::hlc::{Admitted, Drift, Held, Hlc, HlcClock, HlcError, Quarantine, admit};

const fn hlc(physical_ms: u64, logical: u32) -> Hlc {
    Hlc {
        physical_ms,
        logical,
    }
}

#[test]
fn hlc_bytes_big_endian_layout_and_extremes_preserve_lexicographic_order() {
    let samples = [
        Hlc::default(),
        hlc(0, 1),
        hlc(0, u32::MAX),
        hlc(1, 0),
        hlc(0x0102_0304_0506_0708, 0x090A_0B0C),
        hlc(u64::MAX - 1, u32::MAX),
        hlc(u64::MAX, 0),
        hlc(u64::MAX, u32::MAX),
    ];

    assert_eq!(
        hlc(0x0102_0304_0506_0708, 0x090A_0B0C).to_bytes(),
        [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C
        ]
    );

    for pair in samples.windows(2) {
        let lo = pair[0];
        let hi = pair[1];
        assert!(lo < hi);
        assert_eq!(Hlc::from_bytes(lo.to_bytes()), lo);
        assert_eq!(Hlc::from_bytes(hi.to_bytes()), hi);
        assert!(lo.to_bytes() < hi.to_bytes());
    }
}

#[test]
fn zero_max_offset_bound_refuses_any_future_remote_without_mutation() {
    let mut clock = HlcClock::new(0);
    assert_eq!(clock.max_offset_ms(), 0);
    assert_eq!(clock.now(500), Ok(hlc(500, 0)));

    let exact_bound = hlc(500, 7);
    assert_eq!(clock.check(exact_bound, 500), Ok(()));
    assert_eq!(clock.observe(exact_bound, 500), Ok(hlc(500, 8)));

    let before = clock.last();
    let drifted = hlc(501, 0);
    let expected_drift = Drift {
        remote: drifted,
        local_ms: 500,
        ahead_ms: 1,
        max_offset_ms: 0,
    };
    assert_eq!(clock.check(drifted, 500), Err(expected_drift));
    assert_eq!(
        clock.observe(drifted, 500),
        Err(HlcError::Drift(expected_drift))
    );
    assert_eq!(clock.last(), before);
    assert_eq!(
        format!("{expected_drift}"),
        "remote clock is 1 ms ahead of local time, more than the 0 ms bound"
    );
    assert_eq!(
        format!("{}", HlcError::CounterOverflow),
        "hybrid logical clock counter overflow"
    );
}

#[test]
fn u64_max_drift_saturating_sub_and_max_offset_boundary() {
    let unbounded = HlcClock::new(u64::MAX);
    assert_eq!(unbounded.check(hlc(u64::MAX, 0), 0), Ok(()));

    let tight_max = HlcClock::new(u64::MAX - 1);
    let far_future = hlc(u64::MAX, 42);
    assert_eq!(
        tight_max.check(far_future, 0),
        Err(Drift {
            remote: far_future,
            local_ms: 0,
            ahead_ms: u64::MAX,
            max_offset_ms: u64::MAX - 1,
        })
    );
    assert_eq!(tight_max.check(far_future, 1), Ok(()));
    assert_eq!(tight_max.check(far_future, u64::MAX), Ok(()));
}

#[test]
fn observe_tie_breaking_all_four_physical_branches_and_replay_determinism() {
    let trace = [
        (hlc(1_000, 4), 1_000), // (false, true) -> (1000, 5)
        (hlc(1_000, 2), 1_000), // (true, true), last.logical > remote.logical -> (1000, 6)
        (hlc(1_000, 9), 1_000), // (true, true), remote.logical > last.logical -> (1000, 10)
        (hlc(900, 99), 950),    // (true, false), last wins -> (1000, 11)
        (hlc(1_050, 3), 1_020), // (false, true), remote wins -> (1050, 4)
        (hlc(1_040, 8), 1_100), // (false, false), wall wins -> (1100, 0)
    ];

    let mut clock_a = HlcClock::new(500);
    let mut clock_b = HlcClock::new(500);
    let mut stamps_a = Vec::with_capacity(trace.len());
    let mut stamps_b = Vec::with_capacity(trace.len());

    for (remote, now_ms) in trace {
        stamps_a.push(clock_a.observe(remote, now_ms));
        stamps_b.push(clock_b.observe(remote, now_ms));
    }

    assert_eq!(
        stamps_a,
        vec![
            Ok(hlc(1_000, 5)),
            Ok(hlc(1_000, 6)),
            Ok(hlc(1_000, 10)),
            Ok(hlc(1_000, 11)),
            Ok(hlc(1_050, 4)),
            Ok(hlc(1_100, 0)),
        ]
    );
    assert_eq!(stamps_a, stamps_b);
    assert_eq!(clock_a, clock_b);
}

#[test]
fn counter_overflow_at_u32_max_preserves_clock_state_and_recovers_on_next_ms() {
    let mut clock = HlcClock::new(100);
    let mut quarantine: Quarantine<&str> = Quarantine::new(4);

    assert_eq!(clock.now(1_000), Ok(hlc(1_000, 0)));
    let before = clock.last();

    let max_logical_remote = hlc(1_000, u32::MAX);
    assert_eq!(
        clock.observe(max_logical_remote, 1_000),
        Err(HlcError::CounterOverflow)
    );
    assert_eq!(clock.last(), before);

    assert_eq!(
        admit(
            &mut clock,
            &mut quarantine,
            max_logical_remote,
            "overflow-env",
            1_000
        ),
        Admitted::Overflow("overflow-env")
    );
    assert_eq!(clock.last(), before);
    assert!(quarantine.is_empty());

    assert_eq!(clock.now(1_001), Ok(hlc(1_001, 0)));
}

#[test]
fn quarantine_zero_capacity_refuses_immediately_without_clock_mutation() {
    let mut clock = HlcClock::new(50);
    let mut quarantine: Quarantine<&str> = Quarantine::new(0);
    assert!(quarantine.is_empty());
    assert_eq!(quarantine.len(), 0);

    let drifted = hlc(200, 1);
    assert_eq!(quarantine.hold(drifted, "direct"), Held::Full("direct"));

    let expected_drift = Drift {
        remote: drifted,
        local_ms: 100,
        ahead_ms: 100,
        max_offset_ms: 50,
    };
    assert_eq!(
        admit(&mut clock, &mut quarantine, drifted, "via-admit", 100),
        Admitted::Refused(expected_drift, "via-admit")
    );
    assert!(quarantine.is_empty());
    assert_eq!(clock.last(), Hlc::default());
}

#[test]
fn quarantine_duplicate_timestamp_envelopes_release_in_fifo_order() {
    let mut clock = HlcClock::new(100);
    let mut quarantine: Quarantine<&str> = Quarantine::new(8);

    let dup = hlc(500, 2);
    assert!(matches!(
        admit(&mut clock, &mut quarantine, dup, "first", 0),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, hlc(600, 0), "later", 0),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, dup, "second", 0),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, dup, "third", 0),
        Admitted::Quarantined(_)
    ));
    assert_eq!(quarantine.len(), 4);

    let batch_one = quarantine.release(&mut clock, 400);
    assert_eq!(
        batch_one,
        vec![(dup, "first"), (dup, "second"), (dup, "third")]
    );
    assert_eq!(clock.last(), hlc(500, 5));
    assert_eq!(quarantine.len(), 1);

    let batch_two = quarantine.release(&mut clock, 500);
    assert_eq!(batch_two, vec![(hlc(600, 0), "later")]);
    assert_eq!(clock.last(), hlc(600, 1));
    assert!(quarantine.is_empty());
}

#[test]
fn quarantine_partial_release_and_clock_rollback_safety() {
    let mut clock = HlcClock::new(100);
    let mut quarantine: Quarantine<&str> = Quarantine::new(4);

    assert_eq!(quarantine.hold(hlc(300, 0), "t300"), Held::Held);
    assert_eq!(quarantine.hold(hlc(500, 0), "t500"), Held::Held);

    assert_eq!(
        quarantine.release(&mut clock, 200),
        vec![(hlc(300, 0), "t300")]
    );
    let after_first = clock.last();
    assert_eq!(after_first, hlc(300, 1));

    // Local wall clock steps backwards; remaining drifted envelope must stay held
    // and the clock must not regress.
    assert!(quarantine.release(&mut clock, 150).is_empty());
    assert_eq!(clock.last(), after_first);
    assert_eq!(quarantine.len(), 1);

    assert_eq!(
        quarantine.release(&mut clock, 400),
        vec![(hlc(500, 0), "t500")]
    );
    assert_eq!(clock.last(), hlc(500, 1));
    assert!(quarantine.is_empty());
}

#[test]
fn quarantine_head_of_line_counter_overflow_blocks_later_envelopes_until_wall_advances() {
    let mut clock = HlcClock::new(50);
    let mut quarantine: Quarantine<&str> = Quarantine::new(4);

    let poison = hlc(1_000, u32::MAX);
    let benign = hlc(1_005, 0);
    assert!(matches!(
        admit(&mut clock, &mut quarantine, poison, "poison", 0),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, benign, "benign", 0),
        Admitted::Quarantined(_)
    ));
    assert_eq!(quarantine.len(), 2);

    // At now_ms = 1_000, poison is within max_offset_ms, but observing it bumps
    // u32::MAX -> CounterOverflow, halting release for both poison and benign.
    let before = clock.last();
    assert!(quarantine.release(&mut clock, 1_000).is_empty());
    assert_eq!(clock.last(), before);
    assert_eq!(quarantine.len(), 2);

    // Once wall clock advances past poison.physical_ms (1_001 > 1_000), observe
    // takes the (false, false) branch with logical = 0, unblocking release.
    let released = quarantine.release(&mut clock, 1_001);
    assert_eq!(released, vec![(poison, "poison"), (benign, "benign")]);
    assert_eq!(clock.last(), hlc(1_005, 1));
    assert!(quarantine.is_empty());
}

#[test]
fn quarantine_far_future_u64_max_dos_fills_capacity_and_refuses_legitimate_peer() {
    let mut clock = HlcClock::new(100);
    let mut quarantine: Quarantine<&str> = Quarantine::new(2);

    let far_future = hlc(u64::MAX, u32::MAX);
    assert!(matches!(
        admit(&mut clock, &mut quarantine, far_future, "dos-1", 1_000),
        Admitted::Quarantined(_)
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, far_future, "dos-2", 1_000),
        Admitted::Quarantined(_)
    ));
    assert_eq!(quarantine.len(), 2);

    // Normal wall-clock progression cannot drain u64::MAX entries.
    assert!(quarantine.release(&mut clock, 1_000_000).is_empty());
    assert_eq!(quarantine.len(), 2);

    // A legitimate slightly-drifted peer is now refused due to full quarantine.
    let legit = hlc(1_000_200, 0);
    assert!(matches!(
        admit(&mut clock, &mut quarantine, legit, "legit", 1_000_000),
        Admitted::Refused(_, "legit")
    ));
    assert_eq!(clock.last(), Hlc::default());
}
