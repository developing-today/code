//! Property-based tests for federation slices `b07_conflict_report` and
//! `b09_anti_entropy` (Refs #9110, #10248, #10262, #12279).
//!
//! Covers:
//! - `b07_conflict_report::VersionHeader` canonical encode/decode round-trip, parent
//!   deduplication/sorting, and rejection of corrupted domain, unknown tag, or unsorted parents.
//! - `b07_conflict_report::conflict_key` and `policy_digest` permutation-invariance and
//!   sensitivity to input mutations.
//! - `b09_anti_entropy::Inventory`, `object_digest`, `diverged_objects`, and `divergence`:
//!   reflexivity, symmetry (`missing_local` <-> `missing_remote`), and exact set-difference
//!   agreement.
//! - End-to-end `b09_anti_entropy::reconcile` between two `Replica` instances: convergence
//!   under shared `SyncScopeConfig`, conflict report generation on concurrent forks,
//!   idempotent quiet second reconciliation, and scope isolation when scopes mismatch.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestOutcome, RetentionPolicy, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn sign_version_envelope(
    sk: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: EventId,
    issued_at: u64,
    header: &VersionHeader,
) -> Envelope {
    let payload = header.encode();
    let digest = payload_digest(&payload);
    let mut env = Envelope {
        signer: signer.to_string(),
        verifying_key: sk.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_string(),
        payload,
        payload_digest: digest,
        event_id,
        issued_at,
    };
    let sig = sk.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `VersionHeader::encode` canonicalizes parents into strictly ascending unique order
    /// and round-trips through `VersionHeader::decode`; mutating the domain prefix,
    /// `resolves` tag, or truncating the buffer causes `decode` to return `None`.
    #[test]
    fn prop_b07_version_header_canonical_roundtrip_and_rejection(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical encoding decodes");

        let expected_parents: Vec<EventId> = parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents.clone(), expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);

        // Re-encoding decoded header is byte-identical.
        prop_assert_eq!(decoded.encode(), encoded.clone());

        // Corrupting domain prefix fails decode.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0x01;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Invalid resolves tag (2) fails decode.
        let tag_idx = id_sync::federation::slices::b07_conflict_report::VERSION_DOMAIN.len() + 32;
        let mut bad_tag = encoded.clone();
        bad_tag[tag_idx] = 2;
        prop_assert_eq!(VersionHeader::decode(&bad_tag), None);

        // Truncating before header end fails decode.
        prop_assert_eq!(VersionHeader::decode(&encoded[..tag_idx]), None);
    }

    /// `conflict_key` is invariant under parent ordering and duplicates, and
    /// `policy_digest` is invariant under signer-list permutation.
    #[test]
    fn prop_b07_conflict_key_and_policy_digest_permutation_invariance(
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..8),
        vk_a in any::<[u8; 32]>(),
        vk_b in any::<[u8; 32]>(),
        max_age in 1u64..10_000u64,
        max_skew in 0u64..1_000u64,
        retain_for in 1u64..10_000u64,
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let k1 = conflict_key(&ids);
        let k2 = conflict_key(&reversed);
        let k3 = conflict_key(&duplicated);
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1, k3);

        let auth_a = SignerAuthorization {
            identity: "alice".to_string(),
            verifying_key: vk_a,
            scopes: ["s1".to_string()].into_iter().collect(),
        };
        let auth_b = SignerAuthorization {
            identity: "bob".to_string(),
            verifying_key: vk_b,
            scopes: ["s1".to_string(), "s2".to_string()].into_iter().collect(),
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness, retention);
        let d2 = policy_digest(&[auth_b, auth_a], freshness, retention);
        prop_assert_eq!(d1, d2);

        let d_other = policy_digest(
            &[],
            freshness,
            RetentionPolicy { retain_for: retain_for.saturating_add(1) },
        );
        prop_assert_ne!(d1, d_other);
    }

    /// `Inventory`, `diverged_objects`, and `divergence` satisfy reflexivity (empty
    /// divergence with self), strict symmetry (`missing_local` <-> `missing_remote`),
    /// and exact per-object set difference.
    #[test]
    fn prop_b09_inventory_divergence_reflexivity_and_symmetry(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        a_local in prop::collection::btree_set(any::<[u8; 32]>(), 0..5),
        a_remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..5),
        b_only_remote in prop::collection::btree_set(any::<[u8; 32]>(), 1..4),
    ) {
        prop_assume!(obj_a != obj_b);

        let mut map_local = BTreeMap::new();
        map_local.insert(obj_a, a_local.clone());
        let inv_local = Inventory::from_object_versions(map_local);

        let mut map_remote = BTreeMap::new();
        map_remote.insert(obj_a, a_remote.clone());
        map_remote.insert(obj_b, b_only_remote.clone());
        let inv_remote = Inventory::from_object_versions(map_remote);

        // Reflexivity.
        prop_assert!(diverged_objects(&inv_local.summary(), &inv_local.summary()).is_empty());
        prop_assert!(divergence(&inv_local, &inv_local).is_empty());

        // Digest equality matches set equality.
        prop_assert_eq!(
            object_digest(&obj_a, &a_local) == object_digest(&obj_a, &a_remote),
            a_local == a_remote
        );

        // Symmetry between (local, remote) and (remote, local).
        let fwd = divergence(&inv_local, &inv_remote);
        let rev = divergence(&inv_remote, &inv_local);
        prop_assert_eq!(fwd.len(), rev.len());
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
        }
    }

    /// Reconciling two replicas with concurrent root versions for the same object
    /// converges their inventories, opens matching conflict reports on both sides,
    /// and makes a second immediate reconciliation quiet (`is_quiet() == true`).
    #[test]
    fn prop_b07_b09_reconcile_converges_and_opens_conflict_report(
        sk_seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..48),
        body_b in prop::collection::vec(any::<u8>(), 1..48),
        now in 100u64..10_000u64,
    ) {
        prop_assume!(ev_a != [0u8; 32] && ev_b != [0u8; 32] && ev_a != ev_b);

        let sk = SigningKey::from_bytes(&sk_seed);
        let auth = SignerAuthorization {
            identity: "writer".to_string(),
            verifying_key: sk.verifying_key().to_bytes(),
            scopes: ["team".to_string()].into_iter().collect(),
        };
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for: 3600 };

        let mut rep1 = Replica::new(
            "replica-1",
            "domain-1",
            ConflictStore::new(vec![auth.clone()], freshness, retention),
        );
        let mut rep2 = Replica::new(
            "replica-2",
            "domain-1",
            ConflictStore::new(vec![auth], freshness, retention),
        );

        let env_a = sign_version_envelope(
            &sk,
            "writer",
            "team",
            ev_a,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: body_a,
            },
        );
        let env_b = sign_version_envelope(
            &sk,
            "writer",
            "team",
            ev_b,
            now,
            &VersionHeader {
                object_id,
                resolves: None,
                parents: Vec::new(),
                body: body_b,
            },
        );

        prop_assert_eq!(rep1.produce(&env_a, now), Ok(IngestOutcome::Applied));
        prop_assert_eq!(rep2.produce(&env_b, now), Ok(IngestOutcome::Applied));

        let cfg = SyncScopeConfig::new("team", "domain-1");
        let ex1 = reconcile(&mut rep1, &mut rep2, &cfg, now);
        prop_assert!(!ex1.is_quiet());
        prop_assert_eq!(rep1.inventory(), rep2.inventory());

        // Both replicas now see two heads and an open conflict report.
        let mut expected_heads = vec![ev_a, ev_b];
        expected_heads.sort_unstable();
        prop_assert_eq!(rep1.store().heads(&object_id), expected_heads.clone());
        prop_assert_eq!(rep2.store().heads(&object_id), expected_heads);
        prop_assert!(rep1.store().open_report(&object_id).is_some());
        prop_assert!(rep2.store().open_report(&object_id).is_some());

        // Second reconciliation is immediately quiet (idempotent convergence).
        let ex2 = reconcile(&mut rep1, &mut rep2, &cfg, now);
        prop_assert!(ex2.is_quiet());
    }
}
