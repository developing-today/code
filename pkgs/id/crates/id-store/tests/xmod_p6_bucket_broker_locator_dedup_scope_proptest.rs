//! Cross-module Phase 6 property-based tests spanning `bucket_broker`,
//! `bucket_locator`, and `dedup_scope` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use proptest::prelude::*;

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, LocatorBook, LocatorError};
use id_store::dedup_scope::{DedupIndex, DedupScope, SecretTable, StoreKind};

proptest! {
    #[test]
    fn bucket_locator_tenant_isolation_and_key_rotation(
        tenant_a in 1u64..1000u64,
        tenant_b in 1001u64..2000u64,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        key_a2 in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(key_a != key_b);
        prop_assume!(key_a != key_a2);

        let mut book = LocatorBook::new();
        book.register_tenant(tenant_a, BucketKey::from_bytes(key_a));
        book.register_tenant(tenant_b, BucketKey::from_bytes(key_b));
        prop_assert_eq!(book.key_epoch(tenant_a), Some(0));

        let loc_a = book.put(tenant_a, content_id, &plaintext).unwrap();
        let loc_b = book.put(tenant_b, content_id, &plaintext).unwrap();
        prop_assert_ne!(loc_a, loc_b);

        // ObjectKey::from_locator preserves locator bytes exactly.
        let obj_key = ObjectKey::from_locator(&loc_a);
        prop_assert_eq!(obj_key.as_bytes(), loc_a.as_bytes());

        // Same-tenant resolve succeeds; cross-tenant resolve fails closed.
        prop_assert_eq!(book.resolve(tenant_a, &loc_a).unwrap(), content_id);
        prop_assert_eq!(book.resolve(tenant_b, &loc_a), Err(LocatorError::ForeignLocator));

        // Rotating tenant_a's key advances epoch and invalidates old locator.
        book.rotate_key(tenant_a, BucketKey::from_bytes(key_a2)).unwrap();
        prop_assert_eq!(book.key_epoch(tenant_a), Some(1));
        prop_assert_eq!(book.resolve(tenant_a, &loc_a), Err(LocatorError::ForeignLocator));
    }

    #[test]
    fn bucket_broker_isolation_and_grant_revoke_invariants(
        tenant in 1u64..10_000u64,
        principal in "[a-z0-9_\\-]{1,20}",
    ) {
        let bucket = BucketRef {
            bucket_id: "bkt-p6".to_owned(),
            trust_domain: "domain-a".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).unwrap();
        broker.register_tenant(tenant, "domain-a");

        // Missing tenant or principal must fail with MissingIsolation.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some(principal.clone()),
        };
        prop_assert!(matches!(
            broker.authorize(&no_tenant, BucketOp::Get),
            Err(BrokerError::MissingIsolation("tenant"))
        ), "assertion failed");

        let empty_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(String::new()),
        };
        prop_assert!(matches!(
            broker.authorize(&empty_principal, BucketOp::Get),
            Err(BrokerError::MissingIsolation("principal"))
        ), "assertion failed");

        let req = BrokerRequest::new(tenant, principal.clone());
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Err(BrokerError::Unauthorized));

        broker.grant(principal.clone(), tenant, [BucketOp::Get, BucketOp::Head]);
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Ok(tenant));
        prop_assert_eq!(broker.authorize(&req, BucketOp::Put), Err(BrokerError::Unauthorized));

        broker.revoke(&principal, tenant);
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Err(BrokerError::Unauthorized));
    }

    #[test]
    fn dedup_index_local_admit_and_release_reference_counting(
        content in any::<[u8; 32]>(),
        admits in 1usize..=10usize,
    ) {
        let secrets = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        prop_assert_eq!(index.objects(), 0);

        let mut last_key = None;
        for step in 1..=admits {
            let admitted = index.admit(&DedupScope::Local, &content, &secrets).unwrap();
            let key = admitted.key();
            if let Some(prev) = last_key {
                prop_assert_eq!(key, prev);
            }
            last_key = Some(key);
            prop_assert_eq!(index.objects(), 1);
            prop_assert_eq!(index.references(&key), step as u64);
        }

        let key = last_key.unwrap();
        for remaining in (0..admits).rev() {
            index.release(&DedupScope::Local, &content, &secrets).unwrap();
            prop_assert_eq!(index.references(&key), remaining as u64);
        }
    }
}
