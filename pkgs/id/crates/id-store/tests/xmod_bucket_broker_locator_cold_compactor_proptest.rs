//! Cross-module property-based integration tests spanning `bucket_broker`,
//! `bucket_locator`, and `cold_compactor`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};
use id_store::cold_compactor::{ColdEvent, CompactionConfig, SubjectBloom, plan};
use proptest::prelude::*;

fn make_broker() -> Result<BucketBroker<MemoryStorage>, BrokerError> {
    BucketBroker::new(
        BucketRef {
            bucket_id: "bucket-alpha".to_owned(),
            trust_domain: "domain-a".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        },
        MemoryStorage::new(),
    )
}

fn hash_from_seed(seed: u64, salt: u8) -> [u8; 32] {
    let mut input = [0u8; 9];
    input[..8].copy_from_slice(&seed.to_le_bytes());
    input[8] = salt;
    *blake3::hash(&input).as_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ObjectKey::from_locator` bridges `LocatorBook` into `BucketBroker` while
    /// preserving strict cross-tenant isolation, owner plaintext vs. co-tenant
    /// ciphertext separation, and immediate revocation.
    #[test]
    fn prop_locator_to_broker_key_bridge_and_tenant_isolation(
        t1 in 1u64..10_000,
        offset in 1u64..10_000,
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let t2 = t1.wrapping_add(offset);
        prop_assume!(t1 != t2);

        let mut book = LocatorBook::new();
        book.register_tenant(t1, BucketKey::from_bytes(k1));
        book.register_tenant(t2, BucketKey::from_bytes(k2));

        let locator = book
            .put(t1, content, &plaintext)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(book.resolve(t1, &locator), Ok(content));
        prop_assert_eq!(book.resolve(t2, &locator), Err(LocatorError::ForeignLocator));

        let owner_fetch = book
            .fetch(t1, t1, &content)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(owner_fetch, Fetched::Plaintext(plaintext.clone()));

        let cotenant_fetch = book
            .fetch(t2, t1, &content)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let ciphertext = match cotenant_fetch {
            Fetched::CiphertextOnly(bytes) => bytes,
            Fetched::Plaintext(_) => {
                return Err(TestCaseError::fail("co-tenant must never receive plaintext"));
            }
        };
        prop_assert_eq!(ciphertext.len(), plaintext.len());

        let mut broker = make_broker().map_err(|e| TestCaseError::fail(e.to_string()))?;
        broker.register_tenant(t1, "domain-a");
        broker.register_tenant(t2, "domain-a");
        broker.grant("alice", t1, BucketOp::ALL);
        broker.grant("bob", t2, BucketOp::ALL);

        let req_t1 = BrokerRequest::new(t1, "alice");
        let req_t2_as_bob = BrokerRequest::new(t1, "bob");
        let obj_key = ObjectKey::from_locator(&locator);

        broker
            .put(&req_t1, obj_key, ciphertext.clone())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(broker.get(&req_t1, &obj_key), Ok(ciphertext.clone()));
        prop_assert_eq!(broker.head(&req_t1, &obj_key), Ok(ciphertext.len() as u64));
        prop_assert_eq!(broker.list(&req_t1), Ok(vec![obj_key]));

        // Cross-tenant principal cannot access t1's namespace.
        prop_assert_eq!(broker.get(&req_t2_as_bob, &obj_key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.head(&req_t2_as_bob, &obj_key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.list(&req_t2_as_bob), Err(BrokerError::Unauthorized));

        // Revocation takes effect immediately.
        broker.revoke("alice", t1);
        prop_assert_eq!(broker.get(&req_t1, &obj_key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.delete(&req_t1, &obj_key), Err(BrokerError::Unauthorized));
    }

    /// Key rotation advances `key_epoch`, invalidates every prior-epoch locator
    /// with `LocatorError::ForeignLocator`, keeps canonical `ContentId`s stable,
    /// and preserves owner plaintext decryption across multiple rotations.
    #[test]
    fn prop_locator_key_rotation_invalidates_old_locators_and_preserves_plaintext(
        tenant in 1u64..10_000,
        k0 in any::<[u8; 32]>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        items in prop::collection::vec(
            (any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..128)),
            1..=6,
        ),
    ) {
        let cotenant = tenant.wrapping_add(1);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(k0));
        book.register_tenant(cotenant, BucketKey::from_bytes(k1));
        prop_assert_eq!(book.key_epoch(tenant), Some(0));

        // Deduplicate by ContentId keeping last plaintext.
        let mut expected: std::collections::BTreeMap<ContentId, Vec<u8>> =
            std::collections::BTreeMap::new();
        let mut epoch0_locators = Vec::new();
        for (cid, pt) in items {
            let loc = book
                .put(tenant, cid, &pt)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            expected.insert(cid, pt);
            epoch0_locators.push((cid, loc));
        }

        let ep1 = book
            .rotate_key(tenant, BucketKey::from_bytes(k1))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(ep1, 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(1));

        for &(_, old_loc) in &epoch0_locators {
            prop_assert_eq!(book.resolve(tenant, &old_loc), Err(LocatorError::ForeignLocator));
        }

        for (cid, pt) in &expected {
            let loc1 = book
                .locator_for(tenant, cid)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(book.resolve(tenant, &loc1), Ok(*cid));
            prop_assert_eq!(book.fetch(tenant, tenant, cid), Ok(Fetched::Plaintext(pt.clone())));
            { let __pa = matches!(
                book.fetch(cotenant, tenant, cid),
                Ok(Fetched::CiphertextOnly(_))
            ); prop_assert!(__pa); };
        }

        let ep2 = book
            .rotate_key(tenant, BucketKey::from_bytes(k2))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(ep2, 2);
        for (cid, pt) in &expected {
            prop_assert_eq!(book.fetch(tenant, tenant, cid), Ok(Fetched::Plaintext(pt.clone())));
        }
    }

    /// `BucketBroker` enforces mandatory isolation fields, trust-domain matching,
    /// and exact per-operation grant/deny boundaries across `BucketOp::ALL`.
    #[test]
    fn prop_broker_isolation_validation_and_grant_revoke_matrix(
        tenant in 1u64..10_000,
        wrong_domain_tenant in 10_001u64..20_000,
        op_mask in 0u8..32u8,
    ) {
        // Empty bucket_id or trust_domain must fail closed.
        { let __pa = matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: String::new(),
                    trust_domain: "domain-a".to_owned(),
                    mode: TrustMode::Trusted,
                },
                MemoryStorage::new(),
            ),
            Err(BrokerError::MissingIsolation(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: "b1".to_owned(),
                    trust_domain: String::new(),
                    mode: TrustMode::Trusted,
                },
                MemoryStorage::new(),
            ),
            Err(BrokerError::MissingIsolation(_))
        ); prop_assert!(__pa); };

        let mut broker = make_broker().map_err(|e| TestCaseError::fail(e.to_string()))?;
        broker.register_tenant(tenant, "domain-a");
        broker.register_tenant(wrong_domain_tenant, "domain-b");

        let mut granted = Vec::new();
        for (bit, op) in BucketOp::ALL.iter().copied().enumerate() {
            if (op_mask & (1u8 << bit)) != 0 {
                granted.push(op);
            }
        }
        broker.grant("svc", tenant, granted.iter().copied());
        broker.grant("svc", wrong_domain_tenant, BucketOp::ALL);

        // Missing isolation fields on BrokerRequest must fail with MissingIsolation.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some("svc".to_owned()),
        };
        let empty_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(String::new()),
        };
        { let __pa = matches!(
            broker.authorize(&no_tenant, BucketOp::Get),
            Err(BrokerError::MissingIsolation(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            broker.authorize(&empty_principal, BucketOp::Get),
            Err(BrokerError::MissingIsolation(_))
        ); prop_assert!(__pa); };

        // Wrong trust domain is always Unauthorized even with BucketOp::ALL granted.
        let wrong_req = BrokerRequest::new(wrong_domain_tenant, "svc");
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&wrong_req, op), Err(BrokerError::Unauthorized));
        }

        // Granted ops succeed; ungranted ops fail with Unauthorized.
        let req = BrokerRequest::new(tenant, "svc");
        for op in BucketOp::ALL {
            if granted.contains(&op) {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }
    }

    /// `cold_compactor::plan` is order-independent, drops exact duplicates, flags
    /// sort-key forks as `PlanConflict` (excluding them from segments), flags
    /// oversize single-event segments, and builds lossless `SubjectBloom` filters.
    #[test]
    fn prop_cold_compactor_plan_determinism_dedup_conflicts_and_oversize(
        raw_events in prop::collection::vec(
            (
                0usize..2,
                0usize..2,
                "[a-z]{1,6}",
                "[a-z]{1,8}",
                0u64..100,
                100u64..2_500,
                any::<u64>(),
            ),
            1..=12,
        ),
        inject_conflict in any::<bool>(),
    ) {
        let tenants = ["t-alpha", "t-beta"];
        let graphs = ["g-main", "g-aux"];
        let config = CompactionConfig {
            min_bytes: 512,
            target_bytes: 1_024,
            max_bytes: 2_048,
        };
        prop_assert!(config.is_valid());

        // Ensure unique sort keys in the base set, then inject 1 duplicate and optional conflict.
        let mut seen_keys = BTreeSet::new();
        let mut events = Vec::new();
        for (ti, gi, pred, subj, seq, size, seed) in raw_events {
            let key = (
                tenants[ti].to_owned(),
                graphs[gi].to_owned(),
                pred.clone(),
                subj.clone(),
                seq,
            );
            if seen_keys.insert(key) {
                events.push(ColdEvent {
                    tenant: tenants[ti].to_owned(),
                    graph: graphs[gi].to_owned(),
                    predicate: pred,
                    subject: subj,
                    seq,
                    encoded_bytes: size,
                    hash: hash_from_seed(seed, 1),
                });
            }
        }
        prop_assume!(!events.is_empty());

        // Inject one byte-identical duplicate of events[0].
        let dup = events[0].clone();
        events.push(dup);

        // Optionally inject a fork on the last distinct event (if >= 2 distinct events).
        let expect_conflict = inject_conflict && events.len() >= 3;
        let conflict_target = if expect_conflict {
            let mut forked = events[1].clone();
            forked.hash[0] ^= 0xFF;
            let key = (
                forked.tenant.clone(),
                forked.graph.clone(),
                forked.predicate.clone(),
                forked.subject.clone(),
                forked.seq,
            );
            events.push(forked);
            Some(key)
        } else {
            None
        };

        let plan_a = plan(&events, &config);
        let mut reversed = events.clone();
        reversed.reverse();
        let plan_b = plan(&reversed, &config);

        prop_assert_eq!(plan_a.manifest_digest(), plan_b.manifest_digest());
        prop_assert_eq!(&plan_a.segments, &plan_b.segments);
        prop_assert_eq!(&plan_a.conflicts, &plan_b.conflicts);
        prop_assert_eq!(plan_a.duplicates_dropped, 1);

        if let Some(ckey) = conflict_target {
            prop_assert!(plan_a.has_conflicts());
            prop_assert!(plan_a.conflicts.iter().any(|c| c.key == ckey));
        } else {
            prop_assert!(!plan_a.has_conflicts());
        }

        // Verify every planned segment's bloom round-trips and matches oversize count.
        let mut oversize_counted = 0usize;
        for seg in &plan_a.segments {
            if seg.oversize {
                oversize_counted += 1;
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            }
            let encoded = seg.subjects.encode();
            let decoded = SubjectBloom::decode(&encoded)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(&decoded, &seg.subjects);
        }
        prop_assert_eq!(oversize_counted, plan_a.oversize_count());
    }

    /// Encoded `SubjectBloom` filters stored in `BucketBroker` under a
    /// `LocatorBook`-derived `ObjectKey` round-trip without false negatives,
    /// and `BucketBroker::delete` removes them cleanly.
    #[test]
    fn prop_subject_bloom_encode_decode_roundtrip_stored_in_broker_via_locator(
        tenant in 1u64..10_000,
        key_bytes in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        subjects in prop::collection::vec("[a-zA-Z0-9:_-]{1,24}", 1..=20),
    ) {
        let bloom = SubjectBloom::from_subjects(subjects.iter().map(String::as_str));
        prop_assert!(!bloom.is_empty());
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);

        let encoded = bloom.encode();

        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key_bytes));
        let locator = book
            .put(tenant, content, &encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let obj_key = ObjectKey::from_locator(&locator);

        let mut broker = make_broker().map_err(|e| TestCaseError::fail(e.to_string()))?;
        broker.register_tenant(tenant, "domain-a");
        broker.grant("compactor", tenant, BucketOp::ALL);
        let req = BrokerRequest::new(tenant, "compactor");

        broker
            .put(&req, obj_key, encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let fetched = broker
            .get(&req, &obj_key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded = SubjectBloom::decode(&fetched)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(decoded.word_len(), bloom.word_len());
        prop_assert_eq!(decoded.bit_len(), bloom.bit_len());
        for s in &subjects {
            prop_assert!(decoded.may_contain(s));
        }

        broker
            .delete(&req, &obj_key)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(broker.get(&req, &obj_key), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.head(&req, &obj_key), Err(BrokerError::NotFound));
    }
}
