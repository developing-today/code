//! Cross-module property-based integration tests covering `bucket_broker`,
//! `bucket_locator`, and `dedup_scope`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::graph::attribute::TenantId as CoreTenantId;
use id_core::residency::Jurisdiction;
use proptest::prelude::*;

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};

fn core_tenant(ch: char) -> CoreTenantId {
    CoreTenantId::parse(&ch.to_string().repeat(32)).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_locator_broker_isolation_and_key_rotation(
        tenant_a in 1u64..1000,
        tenant_b_delta in 1u64..1000,
        key_a_byte in any::<u8>(),
        key_b_byte in any::<u8>(),
        rot_key_byte in any::<u8>(),
        content_byte in any::<u8>(),
        plaintext in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(key_a_byte != rot_key_byte);
        let tenant_b = tenant_a.saturating_add(tenant_b_delta);
        let content = [content_byte; 32];

        let mut book = LocatorBook::new();
        book.register_tenant(tenant_a, BucketKey::from_bytes([key_a_byte; 32]));
        book.register_tenant(tenant_b, BucketKey::from_bytes([key_b_byte; 32]));

        let loc_a = book.put(tenant_a, content, &plaintext).unwrap();
        prop_assert_eq!(book.resolve(tenant_a, &loc_a), Ok(content));
        prop_assert_eq!(book.resolve(tenant_b, &loc_a), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(
            book.fetch(tenant_a, tenant_a, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        let cotenant_ct = match book.fetch(tenant_b, tenant_a, &content).unwrap() {
            Fetched::CiphertextOnly(ct) => ct,
            Fetched::Plaintext(_) => { prop_assert!(false, "co-tenant must never receive plaintext"); Vec::new() },
        };

        // Store ciphertext in BucketBroker under the opaque locator key.
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "bkt-shared-1".into(),
                trust_domain: "domain-alpha".into(),
                mode: TrustMode::BrokeredUntrusted,
            },
            MemoryStorage::new(),
        )
        .unwrap();
        broker.register_tenant(tenant_a, "domain-alpha");
        broker.register_tenant(tenant_b, "domain-beta");
        broker.grant("svc-a", tenant_a, [BucketOp::Put, BucketOp::Get, BucketOp::Head, BucketOp::List]);

        let obj_key = ObjectKey::from_locator(&loc_a);
        let req_a = BrokerRequest::new(tenant_a, "svc-a");
        let req_b = BrokerRequest::new(tenant_b, "svc-a");
        broker.put(&req_a, obj_key, cotenant_ct.clone()).unwrap();
        prop_assert_eq!(broker.get(&req_a, &obj_key), Ok(cotenant_ct.clone()));
        prop_assert_eq!(broker.head(&req_a, &obj_key), Ok(cotenant_ct.len() as u64));
        prop_assert_eq!(broker.list(&req_a), Ok(vec![obj_key]));
        // Cross-domain tenant is refused before storage access.
        prop_assert_eq!(broker.get(&req_b, &obj_key), Err(BrokerError::Unauthorized));
        // Missing isolation fields are rejected explicitly.
        prop_assert_eq!(
            broker.authorize(&BrokerRequest { tenant: None, principal: Some("svc-a".into()) }, BucketOp::Get),
            Err(BrokerError::MissingIsolation("tenant"))
        );
        prop_assert_eq!(
            broker.authorize(&BrokerRequest { tenant: Some(tenant_a), principal: Some(String::new()) }, BucketOp::Get),
            Err(BrokerError::MissingIsolation("principal"))
        );

        // Key rotation advances epoch, invalidates old locator, and preserves owner plaintext.
        let epoch_before = book.key_epoch(tenant_a).unwrap();
        let epoch_after = book
            .rotate_key(tenant_a, BucketKey::from_bytes([rot_key_byte; 32]))
            .unwrap();
        prop_assert_eq!(epoch_after, epoch_before.saturating_add(1));
        prop_assert_eq!(book.resolve(tenant_a, &loc_a), Err(LocatorError::ForeignLocator));
        let new_loc = book.locator_for(tenant_a, &content).unwrap();
        prop_assert_ne!(new_loc, loc_a);
        prop_assert_eq!(book.resolve(tenant_a, &new_loc), Ok(content));
        prop_assert_eq!(
            book.fetch(tenant_a, tenant_a, &content),
            Ok(Fetched::Plaintext(plaintext))
        );
    }

    #[test]
    fn prop_dedup_scope_isolation_and_shared_bucket_guards(
        secret_a_byte in any::<u8>(),
        secret_b_byte in any::<u8>(),
        content_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let content = *blake3::hash(&content_bytes).as_bytes();
        let t_a = core_tenant('a');
        let t_b = core_tenant('b');
        let jur_eu = Jurisdiction("eu".into());
        let jur_us = Jurisdiction("us".into());
        let jur_empty = Jurisdiction(String::new());

        let mut secrets = SecretTable::default();
        secrets.insert(t_a.clone(), jur_eu.clone(), ScopeSecret::new([secret_a_byte; 32]));
        secrets.insert(t_b.clone(), jur_eu.clone(), ScopeSecret::new([secret_b_byte; 32]));

        let scope_a = DedupScope::Tenant { tenant: t_a.clone(), jurisdiction: jur_eu.clone() };
        let scope_b = DedupScope::Tenant { tenant: t_b, jurisdiction: jur_eu };
        let scope_missing_secret = DedupScope::Tenant { tenant: t_a.clone(), jurisdiction: jur_us };
        let scope_empty_jur = DedupScope::Tenant { tenant: t_a, jurisdiction: jur_empty };

        prop_assert_eq!(
            dedup_key(&scope_empty_jur, &content, &secrets),
            Err(DedupError::EmptyJurisdiction)
        );
        prop_assert_eq!(
            dedup_key(&scope_missing_secret, &content, &secrets),
            Err(DedupError::MissingScopeSecret)
        );

        let mut idx = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(
            idx.admit(&DedupScope::Local, &content, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );

        let adm_a1 = idx.admit(&scope_a, &content, &secrets).unwrap();
        let adm_a2 = idx.admit(&scope_a, &content, &secrets).unwrap();
        let adm_b1 = idx.admit(&scope_b, &content, &secrets).unwrap();
        let adm_pub = idx.admit(&DedupScope::Public, &content, &secrets).unwrap();

        prop_assert!(matches!(adm_a1, Admitted::Stored(_)), "assertion failed");
        prop_assert_eq!(adm_a2, Admitted::Deduplicated(adm_a1.key()));
        prop_assert!(matches!(adm_b1, Admitted::Stored(_)), "assertion failed");
        prop_assert!(matches!(adm_pub, Admitted::Stored(_)), "assertion failed");
        prop_assert_ne!(adm_a1.key(), adm_b1.key());
        prop_assert_ne!(adm_a1.key(), adm_pub.key());
        prop_assert_ne!(adm_b1.key(), adm_pub.key());
        prop_assert_eq!(idx.objects(), 3);

        // Releasing scope_a twice drops only scope_a's object; scope_b and Public stay intact.
        prop_assert_eq!(
            idx.release(&scope_a, &content, &secrets),
            Ok(Released::StillReferenced { remaining: 1 })
        );
        prop_assert_eq!(
            idx.release(&scope_a, &content, &secrets),
            Ok(Released::LastReference { key: adm_a1.key() })
        );
        prop_assert_eq!(
            idx.release(&scope_a, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(idx.references(&adm_b1.key()), 1);
        prop_assert_eq!(idx.references(&adm_pub.key()), 1);
    }

    #[test]
    fn prop_dedup_deletion_eligibility_coordinates_with_generation_authority(
        secret_byte in any::<u8>(),
        payload_byte in any::<u8>(),
        content_bytes in prop::collection::vec(any::<u8>(), 1..64),
        fence_tick in 1u64..1000,
    ) {
        let digest = *blake3::hash(&content_bytes).as_bytes();
        let canonical = CanonicalId {
            content_id: digest,
            payload_id: [payload_byte; 32],
        };
        let t_a = core_tenant('a');
        let jur = Jurisdiction("eu".into());
        let scope = DedupScope::Tenant { tenant: t_a.clone(), jurisdiction: jur.clone() };
        let mut secrets = SecretTable::default();
        secrets.insert(t_a, jur, ScopeSecret::new([secret_byte; 32]));

        let mut dedup = DedupIndex::new(StoreKind::SharedBucket);
        let key = dedup.admit(&scope, &digest, &secrets).unwrap().key();

        let mut auth = GenerationAuthority::new();
        auth.register(canonical).unwrap();

        prop_assert_eq!(
            deletion_eligibility(&dedup, &key, &auth, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
        );

        let _ = dedup.release(&scope, &digest, &secrets).unwrap();
        prop_assert_eq!(
            deletion_eligibility(&dedup, &key, &auth, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
        );

        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        prop_assert_eq!(
            deletion_eligibility(&dedup, &key, &auth, &canonical),
            DeletionEligibility::Eligible
        );
        prop_assert!(deletion_eligibility(&dedup, &key, &auth, &canonical).is_eligible(), "assertion failed");

        let _ = auth.fence_tombstone(&canonical, fence_tick).unwrap();
        prop_assert_eq!(
            deletion_eligibility(&dedup, &key, &auth, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::NotLive)
        );
    }
}
