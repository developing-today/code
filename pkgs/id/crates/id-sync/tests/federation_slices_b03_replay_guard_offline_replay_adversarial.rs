//! Defensive offline-replay and adversarial boundary tests for
//! [`id_sync::federation::slices::b03_replay_guard`].
//!
//! Covers at-most-once event-ID admission vs distinct assertions over the same
//! payload digest, binding-conflict detection on reused event IDs, inclusive
//! freshness/clock-skew boundaries and late-replay expiry precedence, fail-closed
//! clock regression protection, null-ID structural rejection, saturated-ledger
//! non-eviction, and `u64::MAX` timestamp saturation (Refs #10206).

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, LogicalTime, PresentedEvent, ReplayError, ReplayGuard,
};

fn evt(id_byte: u8, payload_byte: u8, issued_at: LogicalTime) -> PresentedEvent {
    PresentedEvent {
        event_id: [id_byte; 32],
        payload_digest: [payload_byte; 32],
        issued_at,
    }
}

#[test]
fn distinct_event_ids_with_same_payload_admit_while_duplicate_event_id_is_replay()
-> Result<(), String> {
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    };
    let mut guard = ReplayGuard::new(window, 8);
    assert_eq!(guard.window(), window);

    let first = guard
        .admit(evt(1, 0xAA, 100), 100)
        .map_err(|err| format!("first admit failed: {err}"))?;
    assert_eq!(first.fresh_until, 160);
    assert_eq!(guard.ledger_len(), 1);
    assert!(guard.contains(&[1u8; 32]));

    // Independent signed event with a different event_id carrying the exact same payload_digest.
    let second = guard
        .admit(evt(2, 0xAA, 100), 101)
        .map_err(|err| format!("second distinct event failed: {err}"))?;
    assert_eq!(second.event_id, [2u8; 32]);
    assert_eq!(guard.ledger_len(), 2);

    // Re-presenting the exact same event_id inside its freshness window is Replay.
    let rep = guard.admit(evt(1, 0xAA, 100), 120);
    assert_eq!(
        rep,
        Err(ReplayError::Replay {
            event_id: [1u8; 32],
            first_seen_at: 100,
        })
    );
    Ok(())
}

#[test]
fn reused_event_id_with_changed_payload_or_issued_at_triggers_binding_conflict()
-> Result<(), String> {
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    };
    let mut guard = ReplayGuard::new(window, 8);
    guard
        .admit(evt(1, 0x10, 100), 100)
        .map_err(|err| format!("initial admit failed: {err}"))?;

    // Altered payload_digest under same event_id -> BindingConflict.
    let bad_payload = guard.admit(evt(1, 0x20, 100), 110);
    assert_eq!(
        bad_payload,
        Err(ReplayError::BindingConflict {
            event_id: [1u8; 32],
            first_seen_at: 100,
        })
    );
    if let Err(err) = bad_payload {
        assert_eq!(err.as_str(), "binding_conflict");
        assert!(!err.is_capacity_or_clock_fault());
    }

    // Altered issued_at under same event_id -> BindingConflict.
    let bad_time = guard.admit(evt(1, 0x10, 105), 110);
    assert_eq!(
        bad_time,
        Err(ReplayError::BindingConflict {
            event_id: [1u8; 32],
            first_seen_at: 100,
        })
    );
    Ok(())
}

#[test]
fn freshness_boundaries_future_skew_and_late_replay_expiry_precedence() -> Result<(), String> {
    let window = FreshnessWindow {
        max_age: 30,
        max_future_skew: 5,
    };
    let mut guard = ReplayGuard::new(window, 8);

    // Exactly at max_future_skew (105 at now=100) is admitted; 106 is NotYetValid.
    assert_eq!(
        guard.admit(evt(1, 1, 106), 100),
        Err(ReplayError::NotYetValid {
            issued_at: 106,
            now: 100,
            max_future_skew: 5,
        })
    );
    guard
        .admit(evt(1, 1, 105), 100)
        .map_err(|err| format!("boundary skew admit failed: {err}"))?;

    // Inclusive freshness boundary: issued_at=105 + max_age=30 => fresh_until=135.
    // Replaying at exact 135 is Replay; at 136 it prunes and returns Expired (never re-admitted).
    assert_eq!(
        guard.admit(evt(1, 1, 105), 135),
        Err(ReplayError::Replay {
            event_id: [1u8; 32],
            first_seen_at: 105,
        })
    );
    assert_eq!(
        guard.admit(evt(1, 1, 105), 136),
        Err(ReplayError::Expired {
            issued_at: 105,
            now: 136,
            max_age: 30,
        })
    );
    assert_eq!(guard.ledger_len(), 0);
    assert!(!guard.contains(&[1u8; 32]));
    Ok(())
}

#[test]
fn clock_regression_fails_closed_and_cannot_reopen_aged_out_event_ids() -> Result<(), String> {
    let window = FreshnessWindow {
        max_age: 10,
        max_future_skew: 2,
    };
    let mut guard = ReplayGuard::new(window, 4);

    guard
        .admit(evt(1, 1, 100), 100)
        .map_err(|err| format!("admit 1 failed: {err}"))?;
    // Advance clock past expiry so event 1 ages out of the ledger.
    guard
        .admit(evt(2, 2, 120), 120)
        .map_err(|err| format!("admit 2 failed: {err}"))?;
    assert!(!guard.contains(&[1u8; 32]));
    assert_eq!(guard.highest_now(), Some(120));

    // Regressing clock back to 105 to replay aged-out event 1 MUST fail with ClockRegressed.
    let reg = guard.admit(evt(1, 1, 100), 105);
    assert_eq!(
        reg,
        Err(ReplayError::ClockRegressed {
            highest_now: 120,
            now: 105,
        })
    );
    if let Err(err) = reg {
        assert_eq!(err.as_str(), "clock_regressed");
        assert!(err.is_capacity_or_clock_fault());
    }
    // Highest observed clock and live ledger remain intact after refusal.
    assert_eq!(guard.highest_now(), Some(120));
    assert!(guard.contains(&[2u8; 32]));
    Ok(())
}

#[test]
fn null_event_id_saturated_ledger_and_u64_max_saturation_fail_closed() -> Result<(), String> {
    let window = FreshnessWindow {
        max_age: 50,
        max_future_skew: 10,
    };
    let mut guard = ReplayGuard::new(window, 1);

    // Null event_id is rejected before advancing highest_now.
    let null_err = guard.admit(evt(0, 1, 100), 100);
    assert_eq!(
        null_err,
        Err(ReplayError::MalformedEnvelope {
            event_id: [0u8; 32],
        })
    );
    assert_eq!(guard.highest_now(), None);

    // Fill capacity=1 with event 1.
    guard
        .admit(evt(1, 1, 100), 100)
        .map_err(|err| format!("admit 1 failed: {err}"))?;
    assert!(guard.is_saturated());
    assert_eq!(guard.remaining_capacity(), 0);

    // New event fails with LedgerSaturated without evicting live event 1.
    assert_eq!(
        guard.admit(evt(2, 2, 101), 101),
        Err(ReplayError::LedgerSaturated { capacity: 1 })
    );
    assert!(guard.contains(&[1u8; 32]));
    assert!(!guard.contains(&[2u8; 32]));

    // Near-u64::MAX timestamps saturate cleanly without wraparound.
    let max_accepted = guard
        .admit(evt(3, 3, u64::MAX - 5), u64::MAX - 5)
        .map_err(|err| format!("near-max admit failed: {err}"))?;
    assert_eq!(max_accepted.fresh_until, u64::MAX);
    assert!(!guard.contains(&[1u8; 32]));
    assert!(guard.contains(&[3u8; 32]));
    Ok(())
}
