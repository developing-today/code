//! Cross-module property-based tests for `bucket_locator` and `bucket_broker`
//! (#4405, #10155, #10168).
//!
//! Covers:
//! - Tenant-scoped locator derivation, `ObjectKey::from_locator` round-trip,
//!   co-tenant ciphertext-only fetches, and broker namespace separation,
//! - Key rotation epoch advancement, old-locator invalidation, and lossless
//!   in-place re-encryption across arbitrary payload lengths,
//! - Reverse-index eviction and ciphertext byte metering on `LocatorBook::remove`,
//! - Mandatory isolation checks (`BucketRef`, `BrokerRequest`) and trust-domain
//!   enforcement without tenant-existence leakage,
//! - Per-operation grant scoping, fine-grained `revoke_ops`, and non-mutation on
//!   refused `put`/`delete`,
//! - End-to-end `LocatorBook` + `BucketBroker<MemoryStorage>` CRUD lifecycle.

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{
    BucketKey, ContentId, Fetched, LocatorBook, LocatorError, TenantId,
};
use proptest::prelude::*;

fn content_id(tag: u8, salt: u8) -> ContentId {
    let mut out = [tag; 32];
    out[0] = salt;
    out[31] = tag ^ salt;
    out
}

fn bucket_key(tag: u8) -> BucketKey {
    BucketKey::from_bytes([tag; 32])
}

fn make_broker(
    bucket_id: &str,
    trust_domain: &str,
) -> Result<BucketBroker<MemoryStorage>, TestCaseError> {
    BucketBroker::new(
        BucketRef {
            bucket_id: bucket_id.to_owned(),
            trust_domain: trust_domain.to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        },
        MemoryStorage::new(),
    )
    .map_err(|err| TestCaseError::fail(format!("BucketBroker::new failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Distinct tenants derive isolated locators, co-tenants receive ciphertext only,
    /// and `BucketBroker` isolates `ObjectKey::from_locator` objects strictly per tenant.
    #[test]
    fn prop_locator_isolation_and_broker_namespace_separation(
        t1 in 1u64..1000u64,
        t2_offset in 1u64..1000u64,
        k1_tag in 1u8..120u8,
        k2_tag in 121u8..250u8,
        c_tag in any::<u8>(),
        c_salt in any::<u8>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let t2: TenantId = t1.saturating_add(t2_offset);
        let content = content_id(c_tag, c_salt);

        let mut book = LocatorBook::new();
        book.register_tenant(t1, bucket_key(k1_tag));
        book.register_tenant(t2, bucket_key(k2_tag));

        let loc1 = book
            .put(t1, content, &plaintext)
            .map_err(|err| TestCaseError::fail(format!("put t1 failed: {err}")))?;
        let loc2 = book
            .put(t2, content, &plaintext)
            .map_err(|err| TestCaseError::fail(format!("put t2 failed: {err}")))?;

        prop_assert_ne!(loc1, loc2);
        prop_assert_eq!(book.resolve(t1, &loc1), Ok(content));
        prop_assert_eq!(book.resolve(t2, &loc2), Ok(content));
        prop_assert_eq!(book.resolve(t2, &loc1), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(t1, &loc2), Err(LocatorError::ForeignLocator));

        prop_assert_eq!(
            book.fetch(t1, t1, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        let ct1 = match book.fetch(t2, t1, &content) {
            Ok(Fetched::CiphertextOnly(bytes)) => bytes,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected CiphertextOnly for co-tenant fetch, got {other:?}"
                )));
            }
        };
        prop_assert_eq!(ct1.len(), plaintext.len());

        let key1 = ObjectKey::from_locator(&loc1);
        prop_assert_eq!(key1.as_bytes(), loc1.as_bytes());

        let mut broker = make_broker("shared-bucket", "prod")?;
        broker.register_tenant(t1, "prod");
        broker.register_tenant(t2, "prod");
        broker.grant("alice", t1, BucketOp::ALL);
        broker.grant("bob", t2, BucketOp::ALL);

        let req1 = BrokerRequest::new(t1, "alice");
        let req2 = BrokerRequest::new(t2, "bob");

        broker
            .put(&req1, key1, ct1.clone())
            .map_err(|err| TestCaseError::fail(format!("broker put failed: {err}")))?;

        let expected_len = u64::try_from(ct1.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        prop_assert_eq!(broker.head(&req1, &key1), Ok(expected_len));
        prop_assert_eq!(broker.get(&req1, &key1), Ok(ct1));
        prop_assert_eq!(broker.list(&req1), Ok(vec![key1]));

        // Co-tenant in same bucket/domain cannot read or list t1's locator key.
        prop_assert_eq!(broker.get(&req2, &key1), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.head(&req2, &key1), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.list(&req2), Ok(Vec::new()));
    }

    /// Key rotation advances epoch, invalidates old locators, re-derives valid new
    /// locators, preserves exact owner plaintext, and maintains accurate byte metering.
    #[test]
    fn prop_locator_key_rotation_invalidates_old_and_preserves_plaintext(
        tenant in 1u64..10_000u64,
        k1_tag in 1u8..120u8,
        k2_tag in 121u8..250u8,
        c_tag in any::<u8>(),
        c_salt in any::<u8>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let content = content_id(c_tag, c_salt);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, bucket_key(k1_tag));

        prop_assert_eq!(book.key_epoch(tenant), Some(0));
        let loc_v0 = book
            .put(tenant, content, &plaintext)
            .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
        prop_assert_eq!(book.resolve(tenant, &loc_v0), Ok(content));

        let new_epoch = book
            .rotate_key(tenant, bucket_key(k2_tag))
            .map_err(|err| TestCaseError::fail(format!("rotate_key failed: {err}")))?;
        prop_assert_eq!(new_epoch, 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(1));

        // Old-epoch locator stops resolving; new-epoch locator resolves to same content ID.
        prop_assert_eq!(book.resolve(tenant, &loc_v0), Err(LocatorError::ForeignLocator));
        let loc_v1 = book
            .locator_for(tenant, &content)
            .map_err(|err| TestCaseError::fail(format!("locator_for failed: {err}")))?;
        prop_assert_ne!(loc_v0, loc_v1);
        prop_assert_eq!(book.resolve(tenant, &loc_v1), Ok(content));

        // Owner still recovers exact plaintext and metering is unchanged.
        prop_assert_eq!(
            book.fetch(tenant, tenant, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        prop_assert_eq!(book.object_count(tenant), Ok(1));
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(plaintext.len()));
        prop_assert_eq!(book.total_ciphertext_bytes(), plaintext.len());
    }

    /// Removing content evicts its reverse locator entry and updates object/byte metering.
    #[test]
    fn prop_locator_remove_evicts_reverse_index_and_updates_metering(
        tenant in 1u64..10_000u64,
        k_tag in any::<u8>(),
        c1_tag in 0u8..127u8,
        c2_tag in 128u8..=255u8,
        p1 in prop::collection::vec(any::<u8>(), 0..=128),
        p2 in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let c1 = content_id(c1_tag, 1);
        let c2 = content_id(c2_tag, 2);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, bucket_key(k_tag));

        let loc1 = book
            .put(tenant, c1, &p1)
            .map_err(|err| TestCaseError::fail(format!("put c1 failed: {err}")))?;
        let loc2 = book
            .put(tenant, c2, &p2)
            .map_err(|err| TestCaseError::fail(format!("put c2 failed: {err}")))?;

        prop_assert_eq!(book.object_count(tenant), Ok(2));
        prop_assert_eq!(book.total_objects(), 2);
        prop_assert_eq!(
            book.tenant_ciphertext_bytes(tenant),
            Ok(p1.len().saturating_add(p2.len()))
        );

        prop_assert_eq!(book.remove(tenant, &c1), Ok(true));
        prop_assert_eq!(book.remove(tenant, &c1), Ok(false));
        prop_assert_eq!(book.contains_content(tenant, &c1), Ok(false));
        prop_assert_eq!(book.contains_content(tenant, &c2), Ok(true));
        prop_assert_eq!(book.resolve(tenant, &loc1), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(tenant, &loc2), Ok(c2));
        prop_assert_eq!(book.object_count(tenant), Ok(1));
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(p2.len()));
    }

    /// `BucketBroker` enforces mandatory isolation fields and refuses unknown or
    /// foreign-domain tenants identically with `BrokerError::Unauthorized`.
    #[test]
    fn prop_broker_mandatory_isolation_and_trust_domain_enforcement(
        in_domain_tenant in 1u64..1000u64,
        other_domain_tenant in 1001u64..2000u64,
        unknown_tenant in 2001u64..3000u64,
    ) {
        // Empty bucket_id or trust_domain fails construction with MissingIsolation.
        prop_assert!(matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: String::new(),
                    trust_domain: "prod".to_owned(),
                    mode: TrustMode::BrokeredUntrusted,
                },
                MemoryStorage::new(),
            ),
            Err(BrokerError::MissingIsolation(_))
        ), "expected MissingIsolation for an empty bucket_id");
        prop_assert!(matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: "shared".to_owned(),
                    trust_domain: String::new(),
                    mode: TrustMode::BrokeredUntrusted,
                },
                MemoryStorage::new(),
            ),
            Err(BrokerError::MissingIsolation(_))
        ), "expected MissingIsolation for an empty trust_domain");

        let mut broker = make_broker("shared", "prod")?;
        broker.register_tenant(in_domain_tenant, "prod");
        broker.register_tenant(other_domain_tenant, "staging");
        broker.grant("alice", in_domain_tenant, BucketOp::ALL);
        broker.grant("alice", other_domain_tenant, BucketOp::ALL);
        broker.grant("alice", unknown_tenant, BucketOp::ALL);

        prop_assert_eq!(broker.tenant_count(), 2);
        prop_assert_eq!(broker.in_domain_tenant_count(), 1);

        // Missing tenant or empty/missing principal fails with MissingIsolation.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some("alice".to_owned()),
        };
        let empty_principal = BrokerRequest {
            tenant: Some(in_domain_tenant),
            principal: Some(String::new()),
        };
        for op in BucketOp::ALL {
            prop_assert!(matches!(
                broker.authorize(&no_tenant, op),
                Err(BrokerError::MissingIsolation(_))
            ));
            prop_assert!(matches!(
                broker.authorize(&empty_principal, op),
                Err(BrokerError::MissingIsolation(_))
            ));
        }

        // Foreign-domain tenant and unknown tenant both return identical Unauthorized.
        let other_req = BrokerRequest::new(other_domain_tenant, "alice");
        let unknown_req = BrokerRequest::new(unknown_tenant, "alice");
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&other_req, op), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.authorize(&unknown_req, op), Err(BrokerError::Unauthorized));
        }
    }

    /// Per-operation grants admit only granted ops, fine-grained `revoke_ops` removes
    /// only revoked ops, and refused mutating operations leave storage untouched.
    #[test]
    fn prop_broker_per_op_grants_and_refused_mutation_invariance(
        tenant in 1u64..10_000u64,
        op_mask in 0u8..32u8,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let mut broker = make_broker("shared", "prod")?;
        broker.register_tenant(tenant, "prod");

        let mut granted = Vec::new();
        for (bit, &op) in BucketOp::ALL.iter().enumerate() {
            if (op_mask & (1u8 << bit)) != 0 {
                granted.push(op);
            }
        }
        if !granted.is_empty() {
            broker.grant("alice", tenant, granted.iter().copied());
        }

        let req = BrokerRequest::new(tenant, "alice");
        for &op in &BucketOp::ALL {
            let expected = if granted.contains(&op) {
                Ok(tenant)
            } else {
                Err(BrokerError::Unauthorized)
            };
            prop_assert_eq!(broker.authorize(&req, op), expected);
        }

        // If Put is not granted, broker.put must fail and leave storage empty.
        let key = ObjectKey::from_bytes([0x55; 32]);
        if !granted.contains(&BucketOp::Put) {
            prop_assert_eq!(
                broker.put(&req, key, payload),
                Err(BrokerError::Unauthorized)
            );
            prop_assert!(broker.storage().is_empty());
            prop_assert_eq!(broker.storage().total_bytes(), 0);
        }

        // Revoking all granted ops empties the grant table.
        if !granted.is_empty() {
            broker.revoke_ops("alice", tenant, granted);
            prop_assert_eq!(broker.grant_entry_count(), 0);
            for &op in &BucketOp::ALL {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }
    }

    /// Full `LocatorBook` + `BucketBroker<MemoryStorage>` lifecycle: `put`, `head`,
    /// `list`, `get`, and idempotent-error `delete` return storage to empty state.
    #[test]
    fn prop_broker_locator_crud_lifecycle(
        tenant in 1u64..10_000u64,
        k_tag in any::<u8>(),
        c_tag in any::<u8>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=192),
    ) {
        let content = content_id(c_tag, 7);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, bucket_key(k_tag));
        book.register_tenant(tenant.saturating_add(1), bucket_key(k_tag.wrapping_add(1)));

        let loc = book
            .put(tenant, content, &plaintext)
            .map_err(|err| TestCaseError::fail(format!("book.put failed: {err}")))?;
        let ct = match book.fetch(tenant.saturating_add(1), tenant, &content) {
            Ok(Fetched::CiphertextOnly(bytes)) => bytes,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected CiphertextOnly, got {other:?}"
                )));
            }
        };

        let key = ObjectKey::from_locator(&loc);
        let mut broker = make_broker("shared-crud", "prod")?;
        broker.register_tenant(tenant, "prod");
        broker.grant("writer", tenant, BucketOp::ALL);
        let req = BrokerRequest::new(tenant, "writer");

        broker
            .put(&req, key, ct.clone())
            .map_err(|err| TestCaseError::fail(format!("broker.put failed: {err}")))?;
        prop_assert_eq!(broker.storage().len(), 1);
        prop_assert_eq!(broker.storage().total_bytes(), ct.len());

        let expected_len = u64::try_from(ct.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        prop_assert_eq!(broker.head(&req, &key), Ok(expected_len));
        prop_assert_eq!(broker.list(&req), Ok(vec![key]));
        prop_assert_eq!(broker.get(&req, &key), Ok(ct));

        prop_assert_eq!(broker.delete(&req, &key), Ok(()));
        prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::NotFound));
        prop_assert!(broker.storage().is_empty());
        prop_assert_eq!(broker.storage().total_bytes(), 0);
        prop_assert_eq!(broker.list(&req), Ok(Vec::new()));
    }
}
