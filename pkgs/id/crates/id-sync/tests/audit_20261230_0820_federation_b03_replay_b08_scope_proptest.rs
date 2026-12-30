//! Property-based tests for `federation::slices::b03_replay_guard` and
//! `federation::slices::b08_sync_scope` (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b08_sync_scope::{
    DEFAULT_CAPACITY, ObjectKind, ScopedRecord, SyncScopeConfig,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

#[test]
fn b03_replay_error_labels_and_b08_constants_are_stable() {
    let cases = [
        (
            ReplayError::MalformedEnvelope { event_id: [0; 32] },
            "malformed_envelope",
            false,
        ),
        (
            ReplayError::NotYetValid {
                issued_at: 20,
                now: 10,
                max_future_skew: 5,
            },
            "not_yet_valid",
            false,
        ),
        (
            ReplayError::Expired {
                issued_at: 1,
                now: 100,
                max_age: 10,
            },
            "expired",
            false,
        ),
        (
            ReplayError::Replay {
                event_id: [1; 32],
                first_seen_at: 10,
            },
            "replay",
            false,
        ),
        (
            ReplayError::BindingConflict {
                event_id: [1; 32],
                first_seen_at: 10,
            },
            "binding_conflict",
            false,
        ),
        (
            ReplayError::LedgerSaturated { capacity: 4 },
            "ledger_saturated",
            true,
        ),
        (
            ReplayError::ClockRegressed {
                highest_now: 20,
                now: 10,
            },
            "clock_regressed",
            true,
        ),
    ];

    for (err, label, is_fault) in cases {
        assert_eq!(err.as_str(), label);
        assert_eq!(err.is_capacity_or_clock_fault(), is_fault);
        assert!(!err.to_string().is_empty());
    }

    assert_eq!(DEFAULT_CAPACITY, 1024);
    assert_eq!(ObjectKind::Content.as_str(), "content");
    assert_eq!(ObjectKind::Tombstone.as_str(), "tombstone");
}

proptest! {
    #[test]
    fn b03_replay_guard_admission_replay_conflict_clock_and_pruning(
        event_id in arb_nonzero_id(),
        other_id in arb_nonzero_id(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        max_age in 1u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
        now in 20_000u64..1_000_000u64,
    ) {
        prop_assume!(event_id != other_id);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), 1);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.remaining_capacity(), 1);
        prop_assert!(!guard.is_saturated());
        prop_assert_eq!(guard.highest_now(), None);

        // All-zero event_id is always rejected as MalformedEnvelope without updating clock.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(malformed, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.highest_now(), None);

        // Too far in future -> NotYetValid.
        let future_ev = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at: now.saturating_add(max_future_skew).saturating_add(1),
        };
        prop_assert!(matches!(
            guard.admit(future_ev, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected the future event to be refused as not yet valid");
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Regressed clock -> ClockRegressed.
        let ev = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(ev, now - 1),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: now - 1,
            })
        );

        // Valid first admission succeeds and saturates capacity=1 ledger.
        let accepted = guard.admit(ev, now).expect("fresh event must be admitted");
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_a);
        prop_assert_eq!(accepted.issued_at, now);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(now));
        prop_assert!(guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());

        // Same event_id + same binding -> Replay.
        prop_assert_eq!(
            guard.admit(ev, now),
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: now,
            })
        );

        // Same event_id + different payload_digest -> BindingConflict.
        let conflict = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: now,
            })
        );

        // Distinct event_id while saturated -> LedgerSaturated.
        let second = PresentedEvent {
            event_id: other_id,
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(second, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Advance past fresh_until: old entry prunes, late re-presentation is Expired,
        // and a fresh distinct event is admitted.
        let later = window.fresh_until(now).saturating_add(1);
        prop_assert!(matches!(
            guard.admit(ev, later),
            Err(ReplayError::Expired { .. })
        ), "expected the late event to be refused as expired");
        prop_assert!(!guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 0);

        let fresh_second = PresentedEvent {
            event_id: other_id,
            payload_digest: payload_a,
            issued_at: later,
        };
        prop_assert!(guard.admit(fresh_second, later).is_ok());
        prop_assert!(guard.contains(&other_id));
    }

    #[test]
    fn b08_sync_scope_config_and_record_expiry_invariants(
        scope in "[a-z0-9_-]{1,16}",
        domain in "[a-z0-9.-]{1,16}",
        record_id in "[a-z0-9_-]{1,16}",
        digest in "[0-9a-f]{16,64}",
        capacity in 0usize..4096,
        admitted_at in any::<u64>(),
        expires_at in prop::option::of(any::<u64>()),
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let mut cfg = SyncScopeConfig::new(scope.clone(), domain.clone()).with_capacity(capacity);
        prop_assert_eq!(cfg.scope.as_str(), scope.as_str());
        prop_assert_eq!(cfg.trust_domain.as_str(), domain.as_str());
        prop_assert_eq!(cfg.capacity, capacity);
        prop_assert_eq!(cfg.retention, None);

        if let Some(window) = retention {
            cfg = cfg.with_retention(window);
        }
        prop_assert_eq!(cfg.retention, retention);

        let mut live = ScopedRecord::live(
            record_id.clone(),
            scope.clone(),
            domain.clone(),
            digest,
            admitted_at,
        );
        live.expires_at = expires_at;
        prop_assert!(!live.is_tombstone());
        prop_assert!(live.authorized);

        let tomb = ScopedRecord::tombstone(record_id, scope, domain, admitted_at);
        prop_assert!(tomb.is_tombstone());
        prop_assert_eq!(tomb.digest, None);

        let expected_expired = expires_at.is_some_and(|at| now >= at)
            || retention.is_some_and(|w| now.saturating_sub(admitted_at) >= w);
        prop_assert_eq!(cfg.expired(&live, now), expected_expired);
    }
}
