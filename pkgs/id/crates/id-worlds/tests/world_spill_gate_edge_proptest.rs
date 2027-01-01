//! Property-based edge-case tests for [`id_worlds::world::spill_gate`].

use id_core::residency::{Evidence, EvidenceVerifier, Scope};
use id_worlds::world::WriteLease;
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use proptest::prelude::*;

struct AlwaysValidVerifier;

impl EvidenceVerifier for AlwaysValidVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

fn host_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,16}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("spill-host".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn replay_pending_lag_is_saturating_difference_and_predicates_mutually_exclusive(
        replayed in any::<u64>(),
        required in any::<u64>(),
    ) {
        let deny = SpillDeny::ReplayPending {
            replayed_position: replayed,
            required_position: required,
        };
        prop_assert!(deny.is_replay_pending());
        prop_assert!(!deny.is_residency());
        prop_assert!(!deny.is_lease());
        prop_assert_eq!(deny.replay_lag(), Some(required.saturating_sub(replayed)));

        let decision = SpillDecision::Deny(vec![deny]);
        prop_assert!(decision.is_deny());
        prop_assert!(!decision.is_allow());
        prop_assert!(decision.has_replay_pending());
        prop_assert!(!decision.has_residency_denial());
        prop_assert!(!decision.has_lease_denial());
    }

    #[test]
    fn unscoped_valid_lease_allows_spill_and_dispatch_invokes_send_once(
        host in host_strategy(),
        epoch in 1u64..1_000u64,
        now_ms in 1_000u64..1_000_000u64,
        ttl_ms in 1u64..600_000u64,
        payload in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let lease = WriteLease {
            holder: Some(host.clone()),
            epoch,
            expires_at_ms: Some(now_ms.saturating_add(ttl_ms)),
            history: Vec::new(),
        };
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host,
            epoch,
            0,
            1_000,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert_eq!(&decision, &SpillDecision::Allow);
        prop_assert!(decision.is_allow());
        prop_assert!(decision.denial_reasons().is_empty());

        let mut sent: Option<Vec<u8>> = None;
        let res = dispatch_spill(&decision, &payload, |bytes| {
            sent = Some(bytes.to_vec());
        });
        prop_assert!(res.is_ok());
        prop_assert_eq!(sent, Some(payload));
    }

    #[test]
    fn foreign_holder_is_denied_and_dispatch_never_invokes_send(
        holder in host_strategy(),
        suffix in "[a-z0-9]{1,5}",
        epoch in 1u64..1_000u64,
        now_ms in 1_000u64..1_000_000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        let caller = format!("{holder}-{suffix}");
        let lease = WriteLease {
            holder: Some(holder),
            epoch,
            expires_at_ms: Some(now_ms.saturating_add(60_000)),
            history: Vec::new(),
        };
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &caller,
            epoch,
            0,
            1_000,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(decision.is_deny());
        prop_assert!(decision.has_lease_denial());

        let mut called = false;
        let res = dispatch_spill(&decision, &payload, |_| {
            called = true;
        });
        prop_assert!(res.is_err());
        prop_assert!(!called);
    }

    #[test]
    fn stale_or_future_epoch_is_denied_even_for_current_holder(
        host in host_strategy(),
        lease_epoch in 2u64..10_000u64,
        delta in 1u64..100u64,
        now_ms in 1_000u64..1_000_000u64,
    ) {
        let lease = WriteLease {
            holder: Some(host.clone()),
            epoch: lease_epoch,
            expires_at_ms: Some(now_ms.saturating_add(60_000)),
            history: Vec::new(),
        };
        let stale_epoch = lease_epoch.saturating_sub(delta);
        let stale = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host,
            stale_epoch,
            0,
            1_000,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(stale.is_deny());
        prop_assert!(stale.has_lease_denial());

        let future_epoch = lease_epoch.saturating_add(delta);
        let future = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host,
            future_epoch,
            0,
            1_000,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(future.is_deny());
        prop_assert!(future.has_lease_denial());
    }

    #[test]
    fn expired_lease_is_denied_at_or_after_expiry_boundary(
        host in host_strategy(),
        epoch in 1u64..1_000u64,
        expires_at_ms in 1_000u64..1_000_000u64,
        lag_ms in 0u64..60_000u64,
    ) {
        let lease = WriteLease {
            holder: Some(host.clone()),
            epoch,
            expires_at_ms: Some(expires_at_ms),
            history: Vec::new(),
        };
        let now_ms = expires_at_ms.saturating_add(lag_ms);
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host,
            epoch,
            0,
            1_000,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(decision.is_deny());
        prop_assert!(decision.has_lease_denial());
    }
}
