//! Cross-module property-based tests for `bucket_broker`, `bucket_locator`,
//! `cold_compactor`, and `gc` (Phase 9 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use id_store::cold_compactor::{CompactionConfig, SubjectBloom};
use id_store::gc::{CandidateState, MANIFEST_SCHEMA, MemoryObjectStore};
use id_store::reference_generation::PhysicalKey;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_locator_book_isolation_rotation_and_broker_roundtrip(
        t_owner in 1u64..=10_000,
        t_other in 10_001u64..=20_000,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        key_rot in any::<[u8; 32]>(),
        cid in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(key_a != key_rot);

        let mut book = LocatorBook::new();
        book.register_tenant(t_owner, BucketKey::from_bytes(key_a));
        book.register_tenant(t_other, BucketKey::from_bytes(key_b));
        prop_assert_eq!(book.key_epoch(t_owner), Some(0));

        let loc_v0 = book.put(t_owner, cid, &payload).unwrap();
        prop_assert_eq!(book.locator_for(t_owner, &cid).unwrap(), loc_v0);
        prop_assert_eq!(book.resolve(t_owner, &loc_v0).unwrap(), cid);
        prop_assert_eq!(book.resolve(t_other, &loc_v0), Err(LocatorError::ForeignLocator));

        // Owner fetches plaintext; co-tenant fetches ciphertext only.
        prop_assert_eq!(
            book.fetch(t_owner, t_owner, &cid).unwrap(),
            Fetched::Plaintext(payload.clone())
        );
        prop_assert!(matches!(
            book.fetch(t_other, t_owner, &cid).unwrap(),
            Fetched::CiphertextOnly(_)
        ), "assertion failed");

        // Rotating tenant key advances epoch, retires old locator, preserves plaintext.
        let epoch1 = book.rotate_key(t_owner, BucketKey::from_bytes(key_rot)).unwrap();
        prop_assert_eq!(epoch1, 1);
        prop_assert_eq!(book.resolve(t_owner, &loc_v0), Err(LocatorError::ForeignLocator));
        let loc_v1 = book.locator_for(t_owner, &cid).unwrap();
        prop_assert_eq!(book.resolve(t_owner, &loc_v1).unwrap(), cid);
        prop_assert_eq!(
            book.fetch(t_owner, t_owner, &cid).unwrap(),
            Fetched::Plaintext(payload.clone())
        );

        // Broker enforces tenant/principal isolation and CRUD ops over ObjectKey::from_locator.
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "bkt-p9".to_owned(),
                trust_domain: "dom-p9".to_owned(),
                mode: TrustMode::BrokeredUntrusted,
            },
            MemoryStorage::new(),
        )
        .unwrap();
        broker.register_tenant(t_owner, "dom-p9");
        broker.grant("alice", t_owner, BucketOp::ALL);

        let req_alice = BrokerRequest::new(t_owner, "alice");
        let req_unauth = BrokerRequest::new(t_owner, "bob");
        let obj_key = ObjectKey::from_locator(&loc_v1);

        prop_assert_eq!(
            broker.put(&req_unauth, obj_key, payload.clone()),
            Err(BrokerError::Unauthorized)
        );
        broker.put(&req_alice, obj_key, payload.clone()).unwrap();
        prop_assert_eq!(broker.get(&req_alice, &obj_key).unwrap(), payload.clone());
        prop_assert_eq!(broker.head(&req_alice, &obj_key).unwrap(), payload.len() as u64);
        prop_assert!(broker.list(&req_alice).unwrap().contains(&obj_key), "assertion failed");
        broker.delete(&req_alice, &obj_key).unwrap();
        prop_assert_eq!(broker.get(&req_alice, &obj_key), Err(BrokerError::NotFound));

        broker.revoke("alice", t_owner);
        prop_assert_eq!(broker.list(&req_alice), Err(BrokerError::Unauthorized));
    }

    #[test]
    fn prop_subject_bloom_no_false_negatives_and_roundtrip(
        subjects in prop::collection::vec("[a-z][a-z0-9:/_-]{1,24}", 1..=20),
    ) {
        prop_assert!(CompactionConfig::default().is_valid(), "assertion failed");

        let refs: Vec<&str> = subjects.iter().map(String::as_str).collect();
        let bloom = SubjectBloom::from_subjects(refs.iter().copied());
        prop_assert!(!bloom.is_empty(), "assertion failed");
        for s in &subjects {
            prop_assert!(bloom.may_contain(s), "assertion failed");
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.word_len(), bloom.word_len());
        prop_assert_eq!(decoded.bit_len(), bloom.bit_len());
        prop_assert_eq!(decoded.hash_count(), bloom.hash_count());
        for s in &subjects {
            prop_assert!(decoded.may_contain(s), "assertion failed");
        }
    }

    #[test]
    fn prop_gc_memory_object_store_accounting(
        key_bytes in any::<[u8; 32]>(),
        size_bytes in 1u64..=1_000_000,
    ) {
        prop_assert_eq!(MANIFEST_SCHEMA, "id/gc-manifest/v1");
        prop_assert!(!CandidateState::Pending.is_terminal(), "assertion failed");

        let key_bytes = PhysicalKey { content_id: key_bytes, generation: 0 };
        let mut store = MemoryObjectStore::new();
        prop_assert_eq!(store.stored_bytes(), 0);
        prop_assert!(store.deletes_issued().is_empty(), "assertion failed");

        store.put(key_bytes, size_bytes);
        prop_assert!(store.contains(&key_bytes), "assertion failed");
        prop_assert_eq!(store.stored_bytes(), size_bytes);
    }
}
