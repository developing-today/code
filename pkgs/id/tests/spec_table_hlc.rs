//! Spec-derived test table: Hybrid Logical Clock & Quarantine (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/hlc.rs` (#22897).
//!
//! - `Hlc::to_bytes` encodes `(physical_ms, logical)` as 12 big-endian bytes
//!   that sort identically to `Hlc`'s lexicographic `Ord` implementation, and
//!   `Hlc::from_bytes` is its exact inverse.
//! - `HlcClock::now(now_ms)` advances `physical_ms` to `now_ms` with
//!   `logical = 0` when `now_ms > last.physical_ms`; otherwise it keeps
//!   `last.physical_ms` and increments `logical`, returning
//!   `HlcError::CounterOverflow` if `logical == u32::MAX`.
//! - `HlcClock::check(remote, now_ms)` admits `remote` when
//!   `remote.physical_ms.saturating_sub(now_ms) <= max_offset_ms` and rejects
//!   strictly larger offsets with `Drift { remote, local_ms, ahead_ms, max_offset_ms }`.
//! - `HlcClock::observe(remote, now_ms)` refuses drifted or overflowing inputs
//!   without mutating `last()`.
//! - `Quarantine::hold` enforces `capacity`, returning `Held::Full(envelope)`
//!   when full, and `Quarantine::release` drains accepted envelopes in
//!   ascending `Hlc` order, stopping at the first envelope that cannot yet be
//!   observed.
//!
//! Coverage statement: covers `Hlc` wire encoding/ordering, `HlcClock::now`,
//! `HlcClock::check`, `HlcClock::observe` (including exact max-offset boundary,
//! tie-breaking, and `CounterOverflow`), `Quarantine::{hold, release}`, and
//! `admit`. Does not cover multi-node network transport or wall-clock sources.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::hlc::{Admitted, Drift, Held, Hlc, HlcClock, HlcError, Quarantine, admit};

#[test]
fn hlc_bytes_roundtrip_and_lexicographic_order() {
    let rows: &[(u64, u32, [u8; 12], &str)] = &[
        (0, 0, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], "zero"),
        (
            0,
            1,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            "logical 1 at ms 0",
        ),
        (1, 0, [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0], "ms 1 logical 0"),
        (
            1,
            u32::MAX,
            [0, 0, 0, 0, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff],
            "ms 1 max logical",
        ),
        (
            0x0102_0304_0506_0708,
            0x090a_0b0c,
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
            "distinct big-endian byte positions",
        ),
        (
            u64::MAX,
            0,
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0],
            "max physical logical 0",
        ),
        (u64::MAX, u32::MAX, [0xff; 12], "max physical and logical"),
    ];

    for (idx, &(physical_ms, logical, expected, note)) in rows.iter().enumerate() {
        let ts = Hlc {
            physical_ms,
            logical,
        };
        assert_eq!(ts.to_bytes(), expected, "row {idx} ({note}) to_bytes");
        assert_eq!(
            Hlc::from_bytes(expected),
            ts,
            "row {idx} ({note}) from_bytes"
        );
    }

    for pair in rows.windows(2) {
        let a = Hlc {
            physical_ms: pair[0].0,
            logical: pair[0].1,
        };
        let b = Hlc {
            physical_ms: pair[1].0,
            logical: pair[1].1,
        };
        assert!(a < b, "expected {a:?} < {b:?}");
        assert!(
            a.to_bytes() < b.to_bytes(),
            "expected bytes({a:?}) < bytes({b:?})"
        );
    }
}

#[test]
fn hlc_clock_local_tick_table() {
    let mut clock = HlcClock::new(500);
    assert_eq!(clock.max_offset_ms(), 500);
    assert_eq!(
        clock.last(),
        Hlc {
            physical_ms: 0,
            logical: 0
        }
    );

    let rows: &[(u64, u64, u32, &str)] = &[
        (100, 100, 0, "wall clock advances past initial 0"),
        (100, 100, 1, "same millisecond bumps logical counter"),
        (
            50,
            100,
            2,
            "backward wall clock preserves physical_ms and bumps logical",
        ),
        (
            100,
            100,
            3,
            "returning to last physical_ms still bumps logical",
        ),
        (
            250,
            250,
            0,
            "strictly greater wall clock resets logical to 0",
        ),
    ];

    for &(now_ms, exp_ms, exp_logical, note) in rows {
        let got = clock.now(now_ms).expect("local tick should succeed");
        let expected = Hlc {
            physical_ms: exp_ms,
            logical: exp_logical,
        };
        assert_eq!(got, expected, "{note}");
        assert_eq!(clock.last(), expected, "last() updated: {note}");
    }
}

#[test]
fn hlc_clock_observe_and_drift_boundary_table() {
    let mut clock = HlcClock::new(500);
    let _ = clock.now(1000).expect("seed clock at 1000");

    // Exact bound: ahead_ms == max_offset_ms (500) is accepted.
    let at_bound = Hlc {
        physical_ms: 1500,
        logical: 7,
    };
    assert_eq!(clock.check(at_bound, 1000), Ok(()));
    let observed = clock
        .observe(at_bound, 1000)
        .expect("remote at exact max_offset_ms must be admitted");
    assert_eq!(
        observed,
        Hlc {
            physical_ms: 1500,
            logical: 8,
        }
    );

    // One millisecond past bound: ahead_ms == 501 > 500 is refused without mutation.
    let past_bound = Hlc {
        physical_ms: 1501,
        logical: 0,
    };
    let expected_drift = Drift {
        remote: past_bound,
        local_ms: 1000,
        ahead_ms: 501,
        max_offset_ms: 500,
    };
    assert_eq!(clock.check(past_bound, 1000), Err(expected_drift));
    assert_eq!(
        clock.observe(past_bound, 1000),
        Err(HlcError::Drift(expected_drift))
    );
    assert_eq!(
        clock.last(),
        Hlc {
            physical_ms: 1500,
            logical: 8,
        },
        "refused remote must leave clock unchanged"
    );

    // Tie on physical_ms == last.physical_ms == remote.physical_ms uses max(logical) + 1.
    let tie = Hlc {
        physical_ms: 1500,
        logical: 12,
    };
    assert_eq!(
        clock.observe(tie, 1200),
        Ok(Hlc {
            physical_ms: 1500,
            logical: 13,
        })
    );

    // Counter overflow on remote logical == u32::MAX leaves clock unchanged.
    let before = clock.last();
    let overflow_remote = Hlc {
        physical_ms: 1600,
        logical: u32::MAX,
    };
    assert_eq!(
        clock.observe(overflow_remote, 1600),
        Err(HlcError::CounterOverflow)
    );
    assert_eq!(clock.last(), before, "overflow must leave clock unchanged");
}

#[test]
fn hlc_quarantine_and_admit_release_order_table() {
    let mut clock = HlcClock::new(500);
    let mut quarantine = Quarantine::new(2);
    assert!(quarantine.is_empty());

    // In-bound envelope is accepted immediately.
    let ok_ts = Hlc {
        physical_ms: 1000,
        logical: 2,
    };
    assert_eq!(
        admit(&mut clock, &mut quarantine, ok_ts, "immediate", 1000),
        Admitted::Accepted(
            Hlc {
                physical_ms: 1000,
                logical: 3,
            },
            "immediate"
        )
    );
    assert_eq!(quarantine.len(), 0);

    // Two drifted envelopes arrive out of timestamp order and fill capacity=2.
    let later = Hlc {
        physical_ms: 2000,
        logical: 1,
    };
    let earlier = Hlc {
        physical_ms: 1800,
        logical: 0,
    };
    assert!(matches!(
        admit(&mut clock, &mut quarantine, later, "second", 1000),
        Admitted::Quarantined(Drift { ahead_ms: 1000, .. })
    ));
    assert!(matches!(
        admit(&mut clock, &mut quarantine, earlier, "first", 1000),
        Admitted::Quarantined(Drift { ahead_ms: 800, .. })
    ));
    assert_eq!(quarantine.len(), 2);

    // Third drifted envelope is refused because quarantine is full.
    let third = Hlc {
        physical_ms: 1900,
        logical: 0,
    };
    assert_eq!(
        admit(&mut clock, &mut quarantine, third, "dropped", 1000),
        Admitted::Refused(
            Drift {
                remote: third,
                local_ms: 1000,
                ahead_ms: 900,
                max_offset_ms: 500,
            },
            "dropped"
        )
    );
    assert_eq!(
        quarantine.hold(third, "still-full"),
        Held::Full("still-full")
    );

    // At now_ms = 1300, only earlier (1800 - 1300 = 500 <= 500) releases; later stays held.
    let first_release = quarantine.release(&mut clock, 1300);
    assert_eq!(first_release, vec![(earlier, "first")]);
    assert_eq!(quarantine.len(), 1);

    // At now_ms = 1500, later (2000 - 1500 = 500 <= 500) releases.
    let second_release = quarantine.release(&mut clock, 1500);
    assert_eq!(second_release, vec![(later, "second")]);
    assert!(quarantine.is_empty());
}
