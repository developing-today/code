//! Property-based tests spanning `b04_signature_suites`, `b08_sync_scope`,
//! `b09_anti_entropy`, and `b17_query_grants` (`id-sync`, Wave 2).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite,
    signing_preimage,
};
use id_sync::federation::slices::b08_sync_scope::{ScopedRecord, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{Inventory, divergence, object_digest};
use id_sync::federation::slices::b17_query_grants::{HOP_CEILING, OriginQuery, QueryError};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b04_signature_suite_preimage_and_allowlist(
        body in prop::collection::vec(any::<u8>(), 0..256),
        suite_id in 2_u16..=u16::MAX,
        pubkey in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(!reg.allows(suite_id));
        prop_assert!(known_suite(suite_id).is_none());

        let pre = signing_preimage(&body);
        prop_assert!(pre.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre[SIGNATURE_DOMAIN_PREFIX.len()], 0);
        prop_assert_eq!(&pre[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());

        // Random bytes without a valid canonical CBOR envelope and signature must fail closed.
        prop_assert!(reg.verify(&garbage, &pubkey).is_err());
    }

    #[test]
    fn b08_b09_scope_expiry_and_anti_entropy_divergence(
        admitted_at in 0_u64..100_000,
        retention in 1_u64..10_000,
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        ev1 in any::<[u8; 32]>(),
        ev2 in any::<[u8; 32]>(),
        ev3 in any::<[u8; 32]>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_retention(retention);
        let live = ScopedRecord::live("rec-1", "scope-a", "domain-a", "dig-1", admitted_at);
        let tomb = ScopedRecord::tombstone("rec-2", "scope-a", "domain-a", admitted_at);
        prop_assert!(!live.is_tombstone());
        prop_assert!(tomb.is_tombstone());
        prop_assert!(!cfg.expired(&live, admitted_at.saturating_add(retention - 1)));
        prop_assert!(cfg.expired(&live, admitted_at.saturating_add(retention)));

        let mut map_left: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        map_left.entry(obj_a).or_default().insert(ev1);
        map_left.entry(obj_b).or_default().insert(ev2);

        let mut map_right: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        map_right.entry(obj_a).or_default().insert(ev1);
        map_right.entry(obj_b).or_default().insert(ev3);

        let inv_left = Inventory::from_object_versions(map_left);
        let inv_right = Inventory::from_object_versions(map_right);

        prop_assert!(divergence(&inv_left, &inv_left).is_empty());
        let d_lr = divergence(&inv_left, &inv_right);
        let d_rl = divergence(&inv_right, &inv_left);
        prop_assert_eq!(d_lr.len(), d_rl.len());
        for (a, b) in d_lr.iter().zip(d_rl.iter()) {
            prop_assert_eq!(a.object_id, b.object_id);
            prop_assert_eq!(&a.missing_local, &b.missing_remote);
            prop_assert_eq!(&a.missing_remote, &b.missing_local);
        }

        let set: BTreeSet<[u8; 32]> = [ev1, ev2].into_iter().collect();
        prop_assert_eq!(object_digest(&obj_a, &set), object_digest(&obj_a, &set));
    }

    #[test]
    fn b17_origin_query_verify_and_expiry_bounds(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 1_u64..100_000,
        ttl in 1_u64..10_000,
        max_hops in 1_u32..=HOP_CEILING,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&key, nonce, binding);
        prop_assert!(query.verify(issued_at).is_ok());
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let mut tampered = query.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(tampered.verify(issued_at), Err(QueryError::BadSignature));

        let bad_hops = OriginQuery::sign(
            &key,
            nonce,
            QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at,
                initial_max_hops: HOP_CEILING + 1,
            },
        );
        prop_assert_eq!(bad_hops.verify(issued_at), Err(QueryError::HopBound));
    }
}
