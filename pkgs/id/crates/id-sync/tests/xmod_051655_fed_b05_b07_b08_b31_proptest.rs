#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b05_signer_binding`,
//! `b07_conflict_report`, `b08_sync_scope`, and `b31_peer_classes` (`#4406`, `#20785`).
//!
//! Covers:
//! - `b05_signer_binding`: `BindingRegistry::bind` / `identity_for` / `is_bound` /
//!   `retire_identity`, `verify_bound_signature` acceptance and fail-closed rejection
//!   of unbound or tampered signatures.
//! - `b07_conflict_report`: `VersionHeader::encode` / `decode` canonical parent
//!   sorting + deduplication, panic-free arbitrary-byte decode, and order-independent
//!   `conflict_key`.
//! - `b08_sync_scope`: `SyncScopeConfig` retention expiry and `plan_exchange`
//!   convergence for identical live record sets vs transfer planning for diffs.
//! - `b31_peer_classes`: `decide` direction enforcement, fail-closed `Unknown`
//!   peer refusal, `SendOnly` inbound refusal, and `CompletenessAuthority` /
//!   `CrossTenantAccess` unconditional denial even for `FullyTrusted`.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingRegistry, key_fingerprint, verify_bound_signature,
};
use id_sync::federation::slices::b07_conflict_report::{VersionHeader, conflict_key};
use id_sync::federation::slices::b08_sync_scope::{
    ScopedRecord, SyncScopeConfig, plan_exchange,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn ascii_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b05_signer_binding_verifies_bound_and_rejects_retired_or_tampered(
        seed in any::<[u8; 32]>(),
        identity in ascii_id_strategy(),
        msg in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let sig = key.sign(&msg).to_bytes();

        prop_assert!(!key_fingerprint(&vk).is_empty());

        let mut reg = BindingRegistry::new();
        // Empty registry fails closed.
        prop_assert!(verify_bound_signature(&reg, &identity, &vk, &msg, &sig).is_err());

        reg.bind(&identity, vk).unwrap();
        prop_assert!(reg.is_bound(&identity, &vk));
        prop_assert_eq!(reg.identity_for(&vk), Some(identity.as_str()));
        prop_assert!(verify_bound_signature(&reg, &identity, &vk, &msg, &sig).is_ok());

        // Tampered message fails verification.
        let mut tampered = msg.clone();
        tampered[0] ^= 0x01;
        prop_assert!(verify_bound_signature(&reg, &identity, &vk, &tampered, &sig).is_err());

        // Retiring the identity revokes future bound verifications.
        prop_assert_eq!(reg.retire_identity(&identity), 1);
        prop_assert!(!reg.is_bound(&identity, &vk));
        prop_assert!(verify_bound_signature(&reg, &identity, &vk, &msg, &sig).is_err());
    }

    #[test]
    fn b07_version_header_canonical_round_trip_and_conflict_key_order_independence(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..128),
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let hdr = VersionHeader {
            object_id,
            resolves,
            parents: vec![p2, p1, p2],
            body: body.clone(),
        };
        let encoded = hdr.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.body, body);

        // Decoded parents are strictly sorted and deduplicated.
        let expected_parents: Vec<[u8; 32]> = BTreeSet::from([p1, p2]).into_iter().collect();
        prop_assert_eq!(decoded.parents, expected_parents);

        // Conflict key is order-independent over version lists.
        prop_assert_eq!(conflict_key(&[p1, p2]), conflict_key(&[p2, p1]));

        // Arbitrary byte decode never panics.
        let _ = VersionHeader::decode(&raw);
    }

    #[test]
    fn b08_and_b31_sync_scope_exchange_and_peer_class_invariants(
        peer_id in ascii_id_strategy(),
        scope in ascii_id_strategy(),
        domain in ascii_id_strategy(),
        rec_a in ascii_id_strategy(),
        rec_b in ascii_id_strategy(),
        now in 1_000u64..10_000,
    ) {
        prop_assume!(rec_a != rec_b);

        let all_ops = BTreeSet::from([
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]);
        let full_policy = PeerPolicy {
            peer_id: peer_id.clone(),
            class: PeerClass::FullyTrusted,
            operations: all_ops.clone(),
            relay_granted: false,
            scope: scope.clone(),
            policy_version: 1,
            valid_from: Some(now - 100),
            expires_at: Some(now + 100),
        };
        let gate = GateEvidence::all_pass();

        // Wrong direction is always refused.
        prop_assert_eq!(
            decide(Some(&full_policy), Operation::AcceptData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        // None / Unknown peer fails closed.
        prop_assert_eq!(
            decide(None, Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // CompletenessAuthority & CrossTenantAccess are never granted by class alone.
        prop_assert!(matches!(
            decide(
                Some(&full_policy),
                Operation::CompletenessAuthority,
                Operation::CompletenessAuthority.direction(),
                &gate,
                now
            ),
            Decision::Deny(_)
        ));
        prop_assert!(matches!(
            decide(
                Some(&full_policy),
                Operation::CrossTenantAccess,
                Operation::CrossTenantAccess.direction(),
                &gate,
                now
            ),
            Decision::Deny(_)
        ));

        // SendOnly refuses inbound AcceptData even with valid gate.
        let send_only = PeerPolicy {
            class: PeerClass::SendOnly,
            ..full_policy.clone()
        };
        prop_assert!(matches!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(_)
        ));

        // Identical in-scope live records yield a converged ExchangePlan.
        let cfg = SyncScopeConfig::new(scope.clone(), domain.clone()).with_retention(500);
        let r1 = ScopedRecord::live(rec_a, scope.clone(), domain.clone(), "dig-a", now - 10);
        let r2 = ScopedRecord::live(rec_b, scope, domain, "dig-b", now - 10);
        let same_plan = plan_exchange(&cfg, &[r1.clone()], &[r1.clone()], Some(&full_policy), &gate, now);
        prop_assert!(same_plan.converged());
        prop_assert!(!same_plan.has_pending_transfer());

        // Missing record on remote triggers pending transfer when policy permits SendData.
        let diff_plan = plan_exchange(&cfg, &[r1, r2], &[], Some(&full_policy), &gate, now);
        prop_assert!(diff_plan.has_pending_transfer());
    }
}
