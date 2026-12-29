#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `federation::slices` B01, B02,
//! B05, and B15 in `id-sync`.
//! Host-side Rust property-test suite operating above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RecordStatus, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, verify_bound_signature,
};
use id_sync::federation::slices::b15_peer_priority::{
    RemoteEntry, RoutingAdvice, SkipReason, plan as plan_peer_priority,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b01_key_lineage_preserves_history_and_enforces_overlap(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 100_u64..10_000,
        rotate_delta in 10_u64..5_000,
        overlap in 1_u64..1_000,
        msg in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(seed1 != seed2);
        let k1 = SigningKey::from_bytes(&seed1);
        let k2 = SigningKey::from_bytes(&seed2);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, enroll_at + 1), Err(LifecycleError::AlreadyEnrolled));

        let sig1 = k1.sign(&msg).to_bytes();
        let rotate_at = enroll_at + rotate_delta;

        // Non-monotonic rotation and duplicate key fail closed.
        prop_assert!(matches!(
            lineage.rotate(vk2, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected NonMonotonicRotation");
        prop_assert_eq!(lineage.rotate(vk1, rotate_at, overlap), Err(LifecycleError::DuplicateKey));

        prop_assert_eq!(lineage.rotate(vk2, rotate_at, overlap), Ok(2));

        // Historical event signed under gen 1 still verifies forever and attributes to gen 1.
        let attr_hist = lineage.verify_at(&vk1, &msg, &sig1, enroll_at).unwrap();
        prop_assert_eq!(attr_hist.generation, 1);

        // Inside overlap window [rotate_at, rotate_at + overlap), gen 1 still verifies.
        let attr_overlap = lineage.verify_at(&vk1, &msg, &sig1, rotate_at + overlap - 1).unwrap();
        prop_assert_eq!(attr_overlap.generation, 1);

        // At and after rotate_at + overlap, gen 1 is rejected.
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg, &sig1, rotate_at + overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected KeyNotValidAtTime");

        // Gen 2 verifies at rotate_at and rejects before rotate_at.
        let sig2 = k2.sign(&msg).to_bytes();
        prop_assert_eq!(lineage.verify_at(&vk2, &msg, &sig2, rotate_at).unwrap().generation, 2);
        prop_assert!(matches!(
            lineage.verify_at(&vk2, &msg, &sig2, rotate_at - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 2, .. })
        ), "expected KeyNotValidAtTime");
    }

    #[test]
    fn b02_revocation_blocks_new_and_sweeps_existing_without_mutating_bytes(
        key_bytes in any::<[u8; 32]>(),
        t_before in 100_u64..1_000,
        t_effective in 1_001_u64..5_000,
        t_after in 5_001_u64..10_000,
        bytes_before in proptest::collection::vec(any::<u8>(), 1..64),
        bytes_after in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let mut reg = RevocationRegistry::new();
        reg.admit("rec-before".to_owned(), key_bytes, "peer-1".to_owned(), t_before, 1, None, bytes_before.clone()).unwrap();
        reg.admit("rec-after".to_owned(), key_bytes, "peer-1".to_owned(), t_after, 1, None, bytes_after.clone()).unwrap();

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            reason: RevocationReason::KeyCompromise,
            effective_from: t_effective,
            effective_until: None,
            recorded_at: t_effective,
        };
        let affected = reg.apply_revocation(rev).unwrap();
        prop_assert_eq!(affected.len(), 2);

        // New admission and relay are denied at and after effective_at.
        prop_assert_eq!(reg.admission_decision(&key_bytes, "peer-1", t_effective), Decision::Deny(DenyReason::RevokedKey));
        prop_assert_eq!(reg.relay_decision(&key_bytes, "peer-1", t_after), Decision::Deny(DenyReason::RevokedKey));

        // Pre-effective record is Flagged (releasable); post-effective record is Quarantined (not releasable).
        let before = reg.find_record("rec-before").unwrap();
        let after = reg.find_record("rec-after").unwrap();
        prop_assert!(matches!(before.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert!(before.status.is_releasable());
        prop_assert_eq!(&before.signed_bytes, &bytes_before);

        prop_assert!(matches!(after.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
        prop_assert!(!after.status.is_releasable());
        prop_assert_eq!(&after.signed_bytes, &bytes_after);
    }

    #[test]
    fn b05_signer_binding_distinguishes_identity_errors_from_crypto(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        id_a in "[a-z]{3,10}",
        id_b in "[a-z]{3,10}",
        preimage in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(seed_a != seed_b && id_a != id_b);
        let ka = SigningKey::from_bytes(&seed_a);
        let kb = SigningKey::from_bytes(&seed_b);
        let vka = ka.verifying_key().to_bytes();
        let vkb = kb.verifying_key().to_bytes();
        let siga = ka.sign(&preimage).to_bytes();
        let sigb = kb.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        // Unbound key fails with UnboundKey even for a valid signature.
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_a, &vka, &preimage, &siga),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");

        reg.bind(&id_a, vka).unwrap();
        reg.bind(&id_b, vkb).unwrap();

        // Bound key + matching identity succeeds.
        let verified = verify_bound_signature(&reg, &id_a, &vka, &preimage, &siga).unwrap();
        prop_assert_eq!(verified.identity, id_a.clone());

        // Valid signature under id_b's key claiming id_a fails with IdentityMismatch.
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_a, &vkb, &preimage, &sigb),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected IdentityMismatch");

        // Retiring id_a immediately makes vka unbound.
        prop_assert_eq!(reg.retire_identity(&id_a), 1);
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_a, &vka, &preimage, &siga),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");
    }

    #[test]
    fn b15_peer_priority_plan_sorts_deduplicates_skips_and_applies_advice(
        priorities in proptest::collection::vec(0_u32..50, 2..8),
        down_idx in 0_usize..8,
        req_bytes in any::<[u8; 32]>(),
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for (i, &prio) in priorities.iter().enumerate() {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry { peer_id: pid.clone(), priority: prio });
            policies.insert(
                pid.clone(),
                PeerPolicy {
                    peer_id: pid,
                    class: PeerClass::AcceptSignedFrom,
                    operations: BTreeSet::new(),
                    relay_granted: false,
                    scope: String::new(),
                    policy_version: 1,
                    valid_from: Some(0),
                    expires_at: None,
                },
            );
        }
        // Add a duplicate of peer-0 and an unknown peer without policy.
        remotes.push(RemoteEntry { peer_id: "peer-0".to_owned(), priority: 0 });
        remotes.push(RemoteEntry { peer_id: "peer-unknown".to_owned(), priority: 0 });

        let mut disabled = BTreeSet::new();
        let disabled_peer = format!("peer-{}", priorities.len() - 1);
        disabled.insert(disabled_peer.clone());

        let req_id = RequestId(req_bytes);
        let plan = plan_peer_priority(req_id, &remotes, &policies, &disabled, None, 1_000);

        // Eligible order is strictly non-decreasing in priority and contains no duplicates.
        let mut seen = BTreeSet::new();
        let mut prev_prio = 0_u32;
        for pid in &plan.order {
            prop_assert!(seen.insert(pid.clone()));
            let idx: usize = pid.strip_prefix("peer-").unwrap().parse().unwrap();
            let p = priorities[idx];
            prop_assert!(p >= prev_prio);
            prev_prio = p;
        }
        prop_assert!(!seen.contains(&disabled_peer));
        prop_assert!(!seen.contains("peer-unknown"));

        // Verify skipped reasons include Disabled and NoPolicy.
        prop_assert!(plan.skipped.iter().any(|(p, r)| p == &disabled_peer && *r == SkipReason::Disabled));
        prop_assert!(plan.skipped.iter().any(|(p, r)| p == "peer-unknown" && *r == SkipReason::NoPolicy));

        // RoutingAdvice marking one eligible peer down demotes it without removing it.
        if !plan.order.is_empty() {
            let target = plan.order[down_idx % plan.order.len()].clone();
            let mut down = BTreeSet::new();
            down.insert(target.clone());
            let advice = RoutingAdvice { down };
            let advised = plan_peer_priority(req_id, &remotes, &policies, &disabled, Some(&advice), 1_000);
            prop_assert_eq!(advised.order.len(), plan.order.len());
            prop_assert_eq!(advised.order.last().map(String::as_str), Some(target.as_str()));
        }
    }
}
