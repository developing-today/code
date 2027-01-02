//! Additive property-based audit tests for `id_worlds::world::spill_gate`
//! (batch `20261228-085102`, `Refs #20785`).
//!
//! Covers:
//! 1. Successor replay barrier (`required_position`), `SpillDeny::replay_lag()`
//!    accounting, non-advancement of replay boundary on lease renewal, and
//!    `dispatch_spill` zero-send on denial vs. single-send on allow.
//! 2. Single-writer lease exclusivity across distinct hosts and mismatched
//!    epochs (dual-writer impossibility).
//! 3. Lease expiry boundary enforcement even under `Scope::Unscoped`.

use id_core::residency::{Evidence, EvidenceVerifier, Scope};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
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

proptest! {
    #[test]
    fn spill_gate_replay_barrier_and_lag_accounting(
        grant_pos in 2u64..=1_000u64,
        renew_delta in 1u64..=500u64,
        replayed_pos in 0u64..=1_600u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let now_s = 1_000_000u64;
        let now_ms = now_s.saturating_mul(1_000);
        let expires_ms = now_ms.saturating_add(600_000);

        let mut lease = WriteLease::bootstrap();
        // The bootstrap holder is `DO_WRITE_LEASE_HOLDER` ("do"), not a
        // named primary; revoking any other holder is rejected.
        if let Err(e) = lease.apply_revoke(
            DO_WRITE_LEASE_HOLDER,
            1,
            "handoff",
            grant_pos.saturating_sub(1),
        ) {
            return Err(TestCaseError::fail(format!("apply_revoke failed: {e}")));
        }
        if let Err(e) = lease.apply_grant("spill-host", 2, Some(expires_ms), grant_pos) {
            return Err(TestCaseError::fail(format!("apply_grant failed: {e}")));
        }
        // Renewing the lease at a higher position must NOT move the replay barrier.
        let renew_pos = grant_pos.saturating_add(renew_delta);
        if let Err(e) = lease.apply_renew(
            "spill-host",
            2,
            expires_ms.saturating_add(60_000),
            renew_pos,
        ) {
            return Err(TestCaseError::fail(format!("apply_renew failed: {e}")));
        }

        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-host",
            2,
            replayed_pos,
            now_s,
            now_ms,
            &AlwaysValidVerifier,
        );

        let mut sent_count = 0usize;
        let mut received = Vec::new();
        let dispatch_res = dispatch_spill(&decision, &payload, |bytes| {
            sent_count = sent_count.saturating_add(1);
            received.extend_from_slice(bytes);
        });

        if replayed_pos < grant_pos {
            prop_assert!(decision.is_deny());
            prop_assert!(!decision.is_allow());
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_lease_denial());
            prop_assert!(!decision.has_residency_denial());
            prop_assert_eq!(sent_count, 0);
            prop_assert!(dispatch_res.is_err());

            let expected_lag = grant_pos.saturating_sub(replayed_pos);
            let lags: Vec<Option<u64>> = decision
                .denial_reasons()
                .iter()
                .map(SpillDeny::replay_lag)
                .collect();
            prop_assert_eq!(lags, vec![Some(expected_lag)]);
        } else {
            prop_assert_eq!(&decision, &SpillDecision::Allow);
            prop_assert!(decision.is_allow());
            prop_assert!(decision.denial_reasons().is_empty());
            prop_assert!(dispatch_res.is_ok());
            prop_assert_eq!(sent_count, 1);
            prop_assert_eq!(received, payload);
        }
    }

    #[test]
    fn spill_gate_single_writer_exclusivity_across_hosts_and_epochs(
        host_a in "[a-z][a-z0-9-]{2,12}",
        host_b in "[a-z][a-z0-9-]{2,12}",
        epoch in 2u64..=100u64,
        wrong_epoch_delta in 1u64..=50u64,
    ) {
        prop_assume!(host_a != host_b);
        let now_s = 2_000_000u64;
        let now_ms = now_s.saturating_mul(1_000);
        let lease = WriteLease {
            holder: Some(host_a.clone()),
            epoch,
            expires_at_ms: Some(now_ms.saturating_add(120_000)),
            history: Vec::new(),
        };

        let d_holder = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_a,
            epoch,
            0,
            now_s,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(d_holder.is_allow());

        // Foreign host at same epoch is denied by lease gate.
        let d_foreign = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_b,
            epoch,
            0,
            now_s,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(d_foreign.is_deny());
        prop_assert!(d_foreign.has_lease_denial());
        let mut sent = 0usize;
        let res = dispatch_spill(&d_foreign, b"copy", |_| {
            sent = sent.saturating_add(1);
        });
        prop_assert!(res.is_err());
        prop_assert_eq!(sent, 0);

        // Same host with wrong epoch is denied by lease gate.
        let wrong_epoch = epoch.saturating_add(wrong_epoch_delta);
        let d_stale_epoch = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_a,
            wrong_epoch,
            0,
            now_s,
            now_ms,
            &AlwaysValidVerifier,
        );
        prop_assert!(d_stale_epoch.is_deny());
        prop_assert!(d_stale_epoch.has_lease_denial());
    }

    #[test]
    fn spill_gate_expired_lease_denies_even_when_unscoped(
        expires_at_ms in 10_000u64..=1_000_000u64,
        offset_ms in 0u64..=10_000u64,
        after_expiry in any::<bool>(),
    ) {
        let now_ms = if after_expiry {
            expires_at_ms.saturating_add(offset_ms)
        } else {
            expires_at_ms.saturating_sub(offset_ms.max(1))
        };
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch: 3,
            expires_at_ms: Some(expires_at_ms),
            history: Vec::new(),
        };

        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            3,
            0,
            now_ms / 1_000,
            now_ms,
            &AlwaysValidVerifier,
        );

        if now_ms >= expires_at_ms {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_lease_denial());
        } else {
            prop_assert!(decision.is_allow());
        }
    }
}
