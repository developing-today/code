//! Property-based invariants for `id_worlds::world::spill_gate` (Refs #20785).

use std::sync::atomic::{AtomicUsize, Ordering};

use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill};
use proptest::prelude::*;

proptest! {
    #[test]
    fn replay_pending_lag_saturates_without_underflow(
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let deny = SpillDeny::ReplayPending {
            replayed_position,
            required_position,
        };
        prop_assert!(deny.is_replay_pending());
        prop_assert!(!deny.is_residency());
        prop_assert!(!deny.is_lease());
        prop_assert_eq!(
            deny.replay_lag(),
            Some(required_position.saturating_sub(replayed_position))
        );

        let decision = SpillDecision::Deny(vec![deny]);
        prop_assert!(decision.is_deny());
        prop_assert!(!decision.is_allow());
        prop_assert!(decision.has_replay_pending());
        prop_assert!(!decision.has_residency_denial());
        prop_assert!(!decision.has_lease_denial());
        prop_assert_eq!(decision.denial_reasons().len(), 1);
    }

    #[test]
    fn dispatch_spill_calls_send_exactly_once_on_allow_and_never_on_deny(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let allow_calls = AtomicUsize::new(0);
        let mut received = Vec::new();
        let allow_res = dispatch_spill(&SpillDecision::Allow, &payload, |bytes| {
            allow_calls.fetch_add(1, Ordering::SeqCst);
            received.extend_from_slice(bytes);
        });
        prop_assert_eq!(allow_res, Ok(()));
        prop_assert_eq!(allow_calls.load(Ordering::SeqCst), 1);
        prop_assert_eq!(received.as_slice(), payload.as_slice());
        prop_assert!(SpillDecision::Allow.is_allow());
        prop_assert!(SpillDecision::Allow.denial_reasons().is_empty());

        let deny_reasons = vec![SpillDeny::ReplayPending {
            replayed_position,
            required_position,
        }];
        let deny_calls = AtomicUsize::new(0);
        let deny_res = dispatch_spill(
            &SpillDecision::Deny(deny_reasons.clone()),
            &payload,
            |_| {
                deny_calls.fetch_add(1, Ordering::SeqCst);
            },
        );
        prop_assert_eq!(deny_res, Err(deny_reasons));
        prop_assert_eq!(deny_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn empty_residency_denial_flags_match(
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let res_deny = SpillDeny::Residency(Vec::new());
        prop_assert!(res_deny.is_residency());
        prop_assert!(!res_deny.is_lease());
        prop_assert!(!res_deny.is_replay_pending());
        prop_assert_eq!(res_deny.replay_lag(), None);

        let decision = SpillDecision::Deny(vec![
            res_deny,
            SpillDeny::ReplayPending {
                replayed_position,
                required_position,
            },
        ]);
        prop_assert!(decision.has_residency_denial());
        prop_assert!(decision.has_replay_pending());
        prop_assert!(!decision.has_lease_denial());
    }
}
