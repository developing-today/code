//! Property-based audit tests for `id_store::bucket_broker` (run 194740).
//!
//! Covers mandatory isolation validation on broker creation and requests,
//! zero-storage-call enforcement for unauthorized/missing-isolation calls,
//! per-(principal, tenant, op) least-privilege grants and `revoke_ops`
//! pruning, strict tenant namespace isolation across `put`/`get`/`head`/
//! `list`/`delete`, and storage error passthrough.

use std::collections::BTreeSet;

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    ObjectStorage, StorageError, TrustMode,
};
use id_store::bucket_locator::TenantId;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct CountingStorage {
    inner: MemoryStorage,
    calls: usize,
    fail_with: Option<String>,
}

impl ObjectStorage for CountingStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.calls += 1;
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        self.inner.get(tenant, key)
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.calls += 1;
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        self.inner.head(tenant, key)
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.calls += 1;
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        self.inner.list(tenant)
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.calls += 1;
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        self.inner.put(tenant, key, bytes)
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        self.calls += 1;
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        self.inner.delete(tenant, key)
    }
}

fn bucket_ref(mode: TrustMode) -> BucketRef {
    BucketRef {
        bucket_id: "shared-bkt-1".to_owned(),
        trust_domain: "domain-alpha".to_owned(),
        mode,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn missing_isolation_rejected_without_touching_storage(
        tenant in any::<TenantId>(),
        key_byte in any::<u8>(),
        use_trusted in any::<bool>(),
    ) {
        let mode = if use_trusted {
            TrustMode::Trusted
        } else {
            TrustMode::BrokeredUntrusted
        };
        prop_assert!(matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: String::new(),
                    trust_domain: "domain-alpha".to_owned(),
                    mode,
                },
                CountingStorage::default()
            ),
            Err(BrokerError::MissingIsolation("bucket_id"))
        ), "expected trust_domain:");
        prop_assert!(matches!(
            BucketBroker::new(
                BucketRef {
                    bucket_id: "bkt".to_owned(),
                    trust_domain: String::new(),
                    mode,
                },
                CountingStorage::default()
            ),
            Err(BrokerError::MissingIsolation("trust_domain"))
        ), "expected trust_domain:");

        let Ok(mut broker) = BucketBroker::new(bucket_ref(mode), CountingStorage::default()) else {
            return Err(TestCaseError::fail("valid BucketRef must succeed"));
        };
        broker.register_tenant(tenant, "domain-alpha");
        let obj_key = ObjectKey::from_bytes([key_byte; 32]);

        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some("alice".to_owned()),
        };
        let no_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: None,
        };
        let empty_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(String::new()),
        };

        for op in BucketOp::ALL {
            prop_assert_eq!(
                broker.authorize(&no_tenant, op),
                Err(BrokerError::MissingIsolation("tenant"))
            );
            prop_assert_eq!(
                broker.authorize(&no_principal, op),
                Err(BrokerError::MissingIsolation("principal"))
            );
            prop_assert_eq!(
                broker.authorize(&empty_principal, op),
                Err(BrokerError::MissingIsolation("principal"))
            );
        }

        prop_assert_eq!(
            broker.get(&no_tenant, &obj_key),
            Err(BrokerError::MissingIsolation("tenant"))
        );
        prop_assert_eq!(
            broker.head(&empty_principal, &obj_key),
            Err(BrokerError::MissingIsolation("principal"))
        );
        prop_assert_eq!(
            broker.list(&no_principal),
            Err(BrokerError::MissingIsolation("principal"))
        );
        prop_assert_eq!(broker.storage().calls, 0);
    }

    #[test]
    fn unauthorized_requests_never_touch_storage_or_leak_presence(
        known_tenant in 1u64..=1000,
        foreign_tenant in 1001u64..=2000,
        unknown_tenant in 2001u64..=3000,
        key_byte in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let mut storage = CountingStorage::default();
        let obj_key = ObjectKey::from_bytes([key_byte; 32]);
        let _ = storage.inner.put(known_tenant, obj_key, payload.clone());
        let _ = storage.inner.put(foreign_tenant, obj_key, payload.clone());

        let Ok(mut broker) = BucketBroker::new(
            bucket_ref(TrustMode::BrokeredUntrusted),
            storage,
        ) else {
            return Err(TestCaseError::fail("broker build failed"));
        };
        broker.register_tenant(known_tenant, "domain-alpha");
        broker.register_tenant(foreign_tenant, "domain-beta");
        broker.grant("alice", foreign_tenant, BucketOp::ALL);

        let ungranted_req = BrokerRequest::new(known_tenant, "alice");
        let foreign_req = BrokerRequest::new(foreign_tenant, "alice");
        let unknown_req = BrokerRequest::new(unknown_tenant, "alice");

        for req in [&ungranted_req, &foreign_req, &unknown_req] {
            prop_assert_eq!(broker.get(req, &obj_key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.head(req, &obj_key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.list(req), Err(BrokerError::Unauthorized));
            prop_assert_eq!(
                broker.put(req, obj_key, vec![1, 2, 3]),
                Err(BrokerError::Unauthorized)
            );
            prop_assert_eq!(broker.delete(req, &obj_key), Err(BrokerError::Unauthorized));
        }

        // Zero backend storage calls were issued for any unauthorized request.
        prop_assert_eq!(broker.storage().calls, 0);
    }

    #[test]
    fn grant_and_revoke_ops_least_privilege_isolation(
        tenant in any::<TenantId>(),
        mask in 0u8..32,
    ) {
        let Ok(mut broker) = BucketBroker::new(
            bucket_ref(TrustMode::Trusted),
            CountingStorage::default(),
        ) else {
            return Err(TestCaseError::fail("broker build failed"));
        };
        broker.register_tenant(tenant, "domain-alpha");

        let mut granted = BTreeSet::new();
        for (bit, op) in BucketOp::ALL.into_iter().enumerate() {
            if (mask & (1u8 << bit)) != 0 {
                granted.insert(op);
            }
        }
        if !granted.is_empty() {
            broker.grant("bob", tenant, granted.iter().copied());
            prop_assert_eq!(broker.grant_entry_count(), 1);
        } else {
            prop_assert_eq!(broker.grant_entry_count(), 0);
        }

        let req = BrokerRequest::new(tenant, "bob");
        for op in BucketOp::ALL {
            if granted.contains(&op) {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }

        // Revoking every granted op via revoke_ops prunes the entry completely.
        broker.revoke_ops("bob", tenant, granted.iter().copied());
        prop_assert_eq!(broker.grant_entry_count(), 0);
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
        }
    }

    #[test]
    fn tenant_namespace_isolation_across_crud_ops(
        tenant_a in 1u64..=1000,
        tenant_b in 1001u64..=2000,
        key_bytes in prop::collection::vec(any::<u8>(), 1..=6),
        payload_a in prop::collection::vec(any::<u8>(), 0..=32),
        payload_b in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let Ok(mut broker) = BucketBroker::new(
            bucket_ref(TrustMode::BrokeredUntrusted),
            MemoryStorage::new(),
        ) else {
            return Err(TestCaseError::fail("broker build failed"));
        };
        broker.register_tenant(tenant_a, "domain-alpha");
        broker.register_tenant(tenant_b, "domain-alpha");
        broker.grant("svc", tenant_a, BucketOp::ALL);
        broker.grant("svc", tenant_b, BucketOp::ALL);

        let req_a = BrokerRequest::new(tenant_a, "svc");
        let req_b = BrokerRequest::new(tenant_b, "svc");

        let mut expected_keys = BTreeSet::new();
        for b in key_bytes {
            let k = ObjectKey::from_bytes([b; 32]);
            expected_keys.insert(k);
            prop_assert_eq!(broker.put(&req_a, k, payload_a.clone()), Ok(()));
            prop_assert_eq!(broker.put(&req_b, k, payload_b.clone()), Ok(()));
        }

        let expected_vec: Vec<ObjectKey> = expected_keys.iter().copied().collect();
        prop_assert_eq!(broker.list(&req_a), Ok(expected_vec.clone()));
        prop_assert_eq!(broker.list(&req_b), Ok(expected_vec.clone()));
        prop_assert_eq!(broker.storage().len(), expected_keys.len() * 2);
        prop_assert_eq!(
            broker.storage().total_bytes(),
            expected_keys.len() * (payload_a.len() + payload_b.len())
        );

        // Deleting all keys in tenant A leaves tenant B untouched.
        for k in &expected_keys {
            prop_assert_eq!(broker.get(&req_a, k), Ok(payload_a.clone()));
            prop_assert_eq!(
                broker.head(&req_a, k),
                Ok(u64::try_from(payload_a.len()).unwrap_or(u64::MAX))
            );
            prop_assert_eq!(broker.delete(&req_a, k), Ok(()));
            prop_assert_eq!(broker.delete(&req_a, k), Err(BrokerError::NotFound));
            prop_assert_eq!(broker.get(&req_a, k), Err(BrokerError::NotFound));
            prop_assert_eq!(broker.get(&req_b, k), Ok(payload_b.clone()));
        }
        prop_assert_eq!(broker.list(&req_a), Ok(Vec::new()));
        prop_assert_eq!(broker.list(&req_b), Ok(expected_vec));
    }

    #[test]
    fn storage_error_passthrough_only_after_authorization(
        tenant in any::<TenantId>(),
        key_byte in any::<u8>(),
        err_msg in "[a-z0-9_-]{1,16}",
    ) {
        let storage = CountingStorage {
            inner: MemoryStorage::new(),
            calls: 0,
            fail_with: Some(err_msg.clone()),
        };
        let Ok(mut broker) = BucketBroker::new(bucket_ref(TrustMode::Trusted), storage) else {
            return Err(TestCaseError::fail("broker build failed"));
        };
        broker.register_tenant(tenant, "domain-alpha");
        let obj_key = ObjectKey::from_bytes([key_byte; 32]);
        let req = BrokerRequest::new(tenant, "alice");

        // Unauthorized call must NOT trigger backend error.
        prop_assert_eq!(broker.get(&req, &obj_key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.storage().calls, 0);

        // Authorized call propagates StorageError::Unavailable unchanged.
        broker.grant("alice", tenant, [BucketOp::Get]);
        prop_assert_eq!(
            broker.get(&req, &obj_key),
            Err(BrokerError::Storage(StorageError::Unavailable(err_msg)))
        );
        prop_assert_eq!(broker.storage().calls, 1);

        // BucketOp metadata checks.
        let mut names = BTreeSet::new();
        for op in BucketOp::ALL {
            names.insert(op.as_str());
            prop_assert_eq!(
                op.is_mutating(),
                matches!(op, BucketOp::Put | BucketOp::Delete)
            );
        }
        prop_assert_eq!(names.len(), BucketOp::ALL.len());
    }

    #[test]
    fn tenant_counts_track_in_domain_vs_foreign(
        registrations in prop::collection::vec((0u64..16, any::<bool>()), 1..=32),
    ) {
        let Ok(mut broker) = BucketBroker::new(
            bucket_ref(TrustMode::Trusted),
            MemoryStorage::new(),
        ) else {
            return Err(TestCaseError::fail("broker build failed"));
        };
        let mut oracle = std::collections::BTreeMap::new();
        for (tid, in_domain) in registrations {
            let domain = if in_domain { "domain-alpha" } else { "domain-other" };
            broker.register_tenant(tid, domain);
            oracle.insert(tid, in_domain);
        }
        prop_assert_eq!(broker.tenant_count(), oracle.len());
        let expected_in_domain = oracle.values().filter(|&&v| v).count();
        prop_assert_eq!(broker.in_domain_tenant_count(), expected_in_domain);
    }
}
