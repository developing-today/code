//! Phase 16 Part 2 cross-module property-based integration tests for
//! `bucket_broker`, `bucket_locator`, `dedup_scope`, `location_index`, and
//! `location_policy` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, LocatorBook, LocatorError};
use id_store::dedup_scope::{DedupIndex, DedupScope, SecretTable, StoreKind};
use id_store::location_index::{
    LOCATIONS_VIEW_KEY, MAX_LABEL_BYTES, RECORD_VERSION, TOMBSTONE_DOMAIN,
};
use id_store::location_policy::ScopeAuthorization;
use proptest::prelude::*;

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_/-]{0,24}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_bucket_locator_tenant_isolation_and_epoch_rotation(
        tenant_a in 1u64..10_000u64,
        tenant_b in 10_001u64..20_000u64,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        key_a_next in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(key_a != key_b);
        prop_assume!(key_a != key_a_next);

        let mut book = LocatorBook::new();
        book.register_tenant(tenant_a, BucketKey::from_bytes(key_a));
        book.register_tenant(tenant_b, BucketKey::from_bytes(key_b));
        prop_assert_eq!(book.key_epoch(tenant_a), Some(0));

        let loc_a = book.put(tenant_a, content_id, &plaintext).unwrap();
        let loc_b = book.put(tenant_b, content_id, &plaintext).unwrap();
        prop_assert_ne!(loc_a, loc_b);

        let obj_key = ObjectKey::from_locator(&loc_a);
        prop_assert_eq!(obj_key.as_bytes(), loc_a.as_bytes());
        prop_assert_eq!(book.resolve(tenant_a, &loc_a).unwrap(), content_id);
        prop_assert_eq!(book.resolve(tenant_b, &loc_a), Err(LocatorError::ForeignLocator));

        book.rotate_key(tenant_a, BucketKey::from_bytes(key_a_next)).unwrap();
        prop_assert_eq!(book.key_epoch(tenant_a), Some(1));
        prop_assert_eq!(book.resolve(tenant_a, &loc_a), Err(LocatorError::ForeignLocator));
    }

    #[test]
    fn prop_bucket_broker_isolation_and_grant_revoke_cycle(
        tenant in 1u64..50_000u64,
        principal in "[a-z0-9_-]{1,20}",
    ) {
        let bucket = BucketRef {
            bucket_id: "bkt-p16".to_owned(),
            trust_domain: "domain-a".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).unwrap();
        broker.register_tenant(tenant, "domain-a");

        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some(principal.clone()),
        };
        prop_assert!(matches!(
            broker.authorize(&no_tenant, BucketOp::Get),
            Err(BrokerError::MissingIsolation("tenant"))
        ));

        let empty_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(String::new()),
        };
        prop_assert!(matches!(
            broker.authorize(&empty_principal, BucketOp::Get),
            Err(BrokerError::MissingIsolation("principal"))
        ));

        let req = BrokerRequest::new(tenant, principal.clone());
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Err(BrokerError::Unauthorized));

        broker.grant(principal.clone(), tenant, [BucketOp::Get, BucketOp::Head]);
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Ok(tenant));
        prop_assert_eq!(broker.authorize(&req, BucketOp::Put), Err(BrokerError::Unauthorized));

        broker.revoke(&principal, tenant);
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Err(BrokerError::Unauthorized));
    }

    #[test]
    fn prop_dedup_index_refcount_symmetry(
        content in any::<[u8; 32]>(),
        admits in 1usize..=8usize,
    ) {
        let secrets = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        prop_assert_eq!(index.objects(), 0);

        let mut stable_key = None;
        for step in 1..=admits {
            let admitted = index.admit(&DedupScope::Local, &content, &secrets).unwrap();
            let key = admitted.key();
            if let Some(prev) = stable_key {
                prop_assert_eq!(key, prev);
            }
            stable_key = Some(key);
            prop_assert_eq!(index.objects(), 1);
            prop_assert_eq!(index.references(&key), step as u64);
        }

        let key = stable_key.unwrap();
        for remaining in (0..admits).rev() {
            index.release(&DedupScope::Local, &content, &secrets).unwrap();
            prop_assert_eq!(index.references(&key), remaining as u64);
        }
    }

    #[test]
    fn prop_location_policy_scope_authorization_and_index_constants(
        ns in label_strategy(),
        tenant in label_strategy(),
        pub_vis in any::<bool>(),
        unver_vis in any::<bool>(),
    ) {
        let anon = ScopeAuthorization::anonymous();
        prop_assert_eq!(anon.namespace_id(), "");
        prop_assert_eq!(anon.tenant_scope(), "");
        prop_assert!(!anon.public_visible());
        prop_assert!(!anon.unverified_visible());

        let scoped = ScopeAuthorization::for_scope(&ns, &tenant)
            .unwrap()
            .with_public_visible(pub_vis)
            .with_unverified_visible(unver_vis);
        prop_assert_eq!(scoped.namespace_id(), ns.as_str());
        prop_assert_eq!(scoped.tenant_scope(), tenant.as_str());
        prop_assert_eq!(scoped.public_visible(), pub_vis);
        prop_assert_eq!(scoped.unverified_visible(), unver_vis);

        prop_assert!(ScopeAuthorization::for_scope("", &tenant).is_err());
        prop_assert!(ScopeAuthorization::for_scope(&ns, "").is_err());

        prop_assert_eq!(RECORD_VERSION, 1);
        prop_assert_eq!(TOMBSTONE_DOMAIN, "id.location-tombstone/v1");
        prop_assert_eq!(LOCATIONS_VIEW_KEY, "locations");
        prop_assert_eq!(MAX_LABEL_BYTES, 256);
    }
}
