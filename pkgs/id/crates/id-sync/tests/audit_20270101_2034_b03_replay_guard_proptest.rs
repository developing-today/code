//! Property-based tests for federation slice `b03_replay_guard`.

#[allow(
    dead_code,
    missing_docs,
    clippy::all,
    clippy::pedantic,
    clippy::nursery
)]
#[path = "../src/federation/slices/b03_replay_guard.rs"]
mod b03;

use b03::{Binding, FreshnessWindow, PresentedEvent};
use proptest::prelude::*;

proptest! {
    #[test]
    fn freshness_window_fresh_until_saturates_without_overflow(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let until = window.fresh_until(issued_at);
        prop_assert_eq!(until, issued_at.saturating_add(max_age));
        prop_assert!(until >= issued_at);
    }

    #[test]
    fn presented_event_binding_preserves_payload_digest_and_issued_at(
        event_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
        let event = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        let expected = Binding {
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(event.binding(), expected);
    }

    #[test]
    fn distinct_event_ids_with_same_payload_share_binding(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest,
            issued_at,
        };
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(ev_a.binding(), ev_b.binding());
        if id_a != id_b {
            prop_assert_ne!(ev_a, ev_b);
        }
    }
}
