#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `b01_key_lifecycle`,
//! `b05_signer_binding`, and `b08_sync_scope` in `id-sync`.
//!
//! Covers key enrollment and monotonic rotation overlap saturation, identity
//! binding and retirement enforcement, exclusion precedence, capacity ordering
//! determinism, and tombstone dominance during scoped exchange planning.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn bump_seed(mut seed: [u8; 32], delta: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(delta);
    seed
}

fn full_trust_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-alpha".to_owned(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn prop_b01_b05_rotation_overlap_saturation_and_bound_attribution(
        seed in any::<[u8; 32]>(),
        t0 in 0_u64..=(u64::MAX - 10),
        step in 1_u64..=10_u64,
        overlap in prop_oneof![Just(0_u64), 1_u64..=100_u64, Just(u64::MAX)],
        msg in prop::collection::vec(any::<u8>(), 0..96),
        flip_idx in 0_usize..64_usize,
    ) {
        let (sk1, vk1) = make_key(seed);
        let (sk2, vk2) = make_key(bump_seed(seed, 1));
        prop_assume!(vk1 != vk2);

        let t1 = t0.saturating_add(step);
        prop_assume!(t1 > t0);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t1), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { current_from: t0, at: t0 })
        );
        prop_assert_eq!(lineage.rotate(vk1, t1, overlap), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));

        let mut registry = BindingRegistry::new();
        prop_assert_eq!(registry.bind("alice", vk1), Ok(()));
        prop_assert_eq!(registry.bind("alice", vk2), Ok(()));
        prop_assert_eq!(registry.key_count_for("alice"), 2);
        prop_assert_eq!(registry.distinct_identity_count(), 1);
        prop_assert!(matches!(
            registry.bind("bob", vk1),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(BindingError::IdentityMismatch)");

        let sig1: [u8; 64] = sk1.sign(&msg).to_bytes();
        let sig2: [u8; 64] = sk2.sign(&msg).to_bytes();

        // The outgoing window is half-open, even when its end saturates.
        let end = t1.saturating_add(overlap);
        let overlaps = t1 < end;
        let old_at = if overlaps { t1 } else { t1 - 1 };
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &sig1, end),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: end })
        );
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, old_at)?;
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t1)?;
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr2.generation, 2);
        prop_assert_eq!(attr1.fingerprint, key_fingerprint(&vk1));
        prop_assert_eq!(attr2.fingerprint, key_fingerprint(&vk2));

        // Bound verification succeeds for "alice" and fails for impersonated "bob".
        let verified = verify_bound_signature(&registry, "alice", &vk1, &msg, &sig1)?;
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk1));
        prop_assert!(matches!(
            verify_bound_signature(&registry, "bob", &vk1, &msg, &sig1),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(BindingError::IdentityMismatch)");

        // Tampered signature is rejected by both lineage and bound verification.
        let mut bad_sig = sig1;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg, &bad_sig, old_at),
            Err(LifecycleError::BadSignature)
        );
        prop_assert_eq!(
            verify_bound_signature(&registry, "alice", &vk1, &msg, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Snapshot counts remain consistent at t1.
        let snap = lineage.snapshot_at(t1);
        prop_assert_eq!(snap.total_generations, 2);
        prop_assert_eq!(snap.current_generation, Some(2));
        prop_assert_eq!(snap.active_at_count, if overlaps { 2 } else { 1 });
        prop_assert_eq!(snap.in_overlap_window, overlaps);
    }

    #[test]
    fn prop_b05_retire_identity_revokes_binding_not_crypto_presence(
        seed in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let (sk_a1, vk_a1) = make_key(seed);
        let (_, vk_a2) = make_key(bump_seed(seed, 1));
        let (_, vk_b1) = make_key(bump_seed(seed, 2));
        prop_assume!(vk_a1 != vk_a2 && vk_a1 != vk_b1 && vk_a2 != vk_b1);

        let mut registry = BindingRegistry::new();
        registry.bind("alice", vk_a1)?;
        registry.bind("alice", vk_a2)?;
        registry.bind("bob", vk_b1)?;
        prop_assert_eq!(registry.distinct_identity_count(), 2);

        let sig: [u8; 64] = sk_a1.sign(&msg).to_bytes();
        prop_assert!(verify_bound_signature(&registry, "alice", &vk_a1, &msg, &sig).is_ok());

        prop_assert_eq!(registry.retire_identity("alice"), 2);
        prop_assert!(!registry.has_identity("alice"));
        prop_assert_eq!(registry.distinct_identity_count(), 1);
        prop_assert!(verify_signature_presence(&vk_a1, &msg, &sig).is_ok());
        prop_assert!(matches!(
            verify_bound_signature(&registry, "alice", &vk_a1, &msg, &sig),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(BindingError::UnboundKey)");
    }

    #[test]
    fn prop_b08_exclusion_precedence_and_capacity_determinism(
        admitted in prop::collection::vec(0_u64..1000_u64, 1..16),
        cap in 0_usize..12_usize,
        now in 1000_u64..2000_u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-1")
            .with_capacity(cap)
            .with_retention(5_000);

        // Precedence: OutsideScope beats TenantBoundary, NotAuthorized, DeletedByPolicy, ExpiredRetention.
        let mut bad_all = ScopedRecord::tombstone("r-bad", "scope-other", "tenant-other", 0);
        bad_all.authorized = false;
        bad_all.expires_at = Some(1);
        prop_assert_eq!(
            exclusion(&bad_all, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );
        bad_all.scope = "scope-a".to_owned();
        prop_assert_eq!(
            exclusion(&bad_all, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );
        bad_all.trust_domain = "tenant-1".to_owned();
        prop_assert_eq!(
            exclusion(&bad_all, ObjectKind::Content, &cfg, now),
            Some(Exclusion::NotAuthorized)
        );
        bad_all.authorized = true;
        prop_assert_eq!(
            exclusion(&bad_all, ObjectKind::Content, &cfg, now),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&bad_all, ObjectKind::Tombstone, &cfg, now),
            Some(Exclusion::ExpiredRetention)
        );

        // within_capacity is deterministic under input reversal and bounded by config.capacity.
        let records: Vec<ScopedRecord> = admitted
            .iter()
            .enumerate()
            .map(|(i, &ts)| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "scope-a",
                    "tenant-1",
                    format!("dig-{i:02}"),
                    ts,
                )
            })
            .collect();
        let mut reversed = records.clone();
        reversed.reverse();

        let (kept_a, held_a) = within_capacity(&records, &cfg, now);
        let (kept_b, held_b) = within_capacity(&reversed, &cfg, now);
        prop_assert!(kept_a.len() <= cap);
        prop_assert_eq!(kept_a.len() + held_a.len(), records.len());
        let ids_a: Vec<&str> = kept_a.iter().map(|r| r.record_id.as_str()).collect();
        let ids_b: Vec<&str> = kept_b.iter().map(|r| r.record_id.as_str()).collect();
        prop_assert_eq!(ids_a, ids_b);
        prop_assert_eq!(held_a, held_b);
    }

    #[test]
    fn prop_b08_plan_exchange_convergence_and_tombstone_dominance(
        count in 1_usize..8_usize,
        tomb_idx in 0_usize..8_usize,
        now in 100_u64..500_u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-sync", "tenant-main").with_capacity(64);
        let policy = full_trust_policy("scope-sync");
        let gate = GateEvidence::all_pass();

        let live_records: Vec<ScopedRecord> = (0..count)
            .map(|i| {
                ScopedRecord::live(
                    format!("id-{i}"),
                    "scope-sync",
                    "tenant-main",
                    format!("digest-{i}"),
                    10 + i as u64,
                )
            })
            .collect();

        // Identical live sets converge with zero pending transfers.
        let same_plan = plan_exchange(&cfg, &live_records, &live_records, Some(&policy), &gate, now);
        prop_assert!(same_plan.converged());
        prop_assert_eq!(same_plan.pending_transfer_count(), 0);

        // Tombstone on local side must never push content; it schedules tombstone push instead.
        let target_idx = tomb_idx % count;
        let target_id = format!("id-{target_idx}");
        let mut local_with_tomb = live_records.clone();
        local_with_tomb[target_idx] =
            ScopedRecord::tombstone(&target_id, "scope-sync", "tenant-main", 50);

        let tomb_plan = plan_exchange(
            &cfg,
            &local_with_tomb,
            &live_records,
            Some(&policy),
            &gate,
            now,
        );
        prop_assert!(!tomb_plan.push_content.contains(&target_id));
        prop_assert!(!tomb_plan.pull_content.contains(&target_id));
        prop_assert!(tomb_plan.push_tombstones.contains(&target_id));
    }
}
