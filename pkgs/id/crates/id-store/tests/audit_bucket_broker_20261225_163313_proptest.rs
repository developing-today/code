#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Property-based audit tests for `id_store::bucket_broker`.
//!
//! Producer batch: `id-store-audit-bucket-broker-20261225-163313-v1` (Refs #4405).

use std::collections::{BTreeMap, BTreeSet};

use id_core::port::{PORT_CONTRACT_VERSION, Port, PortKind};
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

impl CountingStorage {
    fn check_and_count(&mut self) -> Result<(), StorageError> {
        self.calls += 1;
        if let Some(msg) = &self.fail_with {
            return Err(StorageError::Unavailable(msg.clone()));
        }
        Ok(())
    }
}

impl ObjectStorage for CountingStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.check_and_count()?;
        self.inner.get(tenant, key)
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.check_and_count()?;
        self.inner.head(tenant, key)
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.check_and_count()?;
        self.inner.list(tenant)
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.check_and_count()?;
        self.inner.put(tenant, key, bytes)
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        self.check_and_count()?;
        self.inner.delete(tenant, key)
    }
}

fn arb_non_empty_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,15}"
}

fn arb_trust_mode() -> impl Strategy<Value = TrustMode> {
    prop_oneof![Just(TrustMode::Trusted), Just(TrustMode::BrokeredUntrusted)]
}

fn arb_op_subset() -> impl Strategy<Value = BTreeSet<BucketOp>> {
    proptest::collection::btree_set(
        prop_oneof![
            Just(BucketOp::Get),
            Just(BucketOp::List),
            Just(BucketOp::Head),
            Just(BucketOp::Put),
            Just(BucketOp::Delete),
        ],
        0..=5,
    )
}

proptest! {
    #[test]
    fn prop_bucket_broker_mandatory_isolation_and_port_descriptor(
        bucket_id in arb_non_empty_id(),
        trust_domain in arb_non_empty_id(),
        mode in arb_trust_mode(),
        tenant in any::<TenantId>(),
    ) {
        // Missing bucket_id always fails first.
        let empty_bucket = BucketRef {
            bucket_id: String::new(),
            trust_domain: String::new(),
            mode,
        };
        prop_assert_eq!(
            BucketBroker::new(empty_bucket, MemoryStorage::new()).err(),
            Some(BrokerError::MissingIsolation("bucket_id"))
        );

        // Missing trust_domain fails next.
        let empty_domain = BucketRef {
            bucket_id: bucket_id.clone(),
            trust_domain: String::new(),
            mode,
        };
        prop_assert_eq!(
            BucketBroker::new(empty_domain, MemoryStorage::new()).err(),
            Some(BrokerError::MissingIsolation("trust_domain"))
        );

        // Valid isolation config constructs and populates PortDescriptor.
        let valid_ref = BucketRef {
            bucket_id: bucket_id.clone(),
            trust_domain: trust_domain.clone(),
            mode,
        };
        let broker = BucketBroker::new(valid_ref.clone(), MemoryStorage::new())
            .expect("valid bucket config constructs");
        prop_assert_eq!(broker.bucket(), &valid_ref);
        prop_assert_eq!(broker.descriptor().kind, PortKind::ObjectBucket);
        prop_assert_eq!(broker.descriptor().contract_version, PORT_CONTRACT_VERSION);
        prop_assert_eq!(&broker.descriptor().resource_id, &bucket_id);
        prop_assert_eq!(&broker.descriptor().scope, &trust_domain);

        // Requests missing tenant or principal (None or empty) fail with MissingIsolation.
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
    }

    #[test]
    fn prop_unauthorized_requests_never_reach_storage(
        tenant_in in any::<TenantId>(),
        tenant_other_domain in any::<TenantId>(),
        tenant_unknown in any::<TenantId>(),
        principal in arb_non_empty_id(),
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assume!(tenant_in != tenant_other_domain);
        prop_assume!(tenant_in != tenant_unknown);
        prop_assume!(tenant_other_domain != tenant_unknown);

        let mut storage = CountingStorage::default();
        let key = ObjectKey::from_bytes(key_bytes);
        // Pre-populate storage directly so we prove Unauthorized never probes existence.
        storage
            .inner
            .put(tenant_in, key, payload.clone())
            .expect("seed inner storage");
        storage
            .inner
            .put(tenant_other_domain, key, payload.clone())
            .expect("seed other-domain storage");

        let bucket = BucketRef {
            bucket_id: "b-audit".to_owned(),
            trust_domain: "prod".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, storage).expect("init broker");
        broker.register_tenant(tenant_in, "prod");
        broker.register_tenant(tenant_other_domain, "other-domain");
        // Grant all ops on wrong-domain tenant to prove domain mismatch still denies.
        broker.grant(principal.clone(), tenant_other_domain, BucketOp::ALL);
        // Grant nothing on tenant_in and nothing on tenant_unknown.

        for tenant in [tenant_in, tenant_other_domain, tenant_unknown] {
            let req = BrokerRequest::new(tenant, principal.clone());
            prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.head(&req, &key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.list(&req), Err(BrokerError::Unauthorized));
            prop_assert_eq!(
                broker.put(&req, key, payload.clone()),
                Err(BrokerError::Unauthorized)
            );
            prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::Unauthorized));
        }
        prop_assert_eq!(broker.storage().calls, 0);
    }

    #[test]
    fn prop_grant_revoke_and_revoke_ops_set_algebra(
        tenant_a in any::<TenantId>(),
        tenant_b in any::<TenantId>(),
        principal in arb_non_empty_id(),
        initial_ops in arb_op_subset(),
        extra_ops in arb_op_subset(),
        removed_ops in arb_op_subset(),
    ) {
        prop_assume!(tenant_a != tenant_b);

        let bucket = BucketRef {
            bucket_id: "b-grants".to_owned(),
            trust_domain: "dom-a".to_owned(),
            mode: TrustMode::Trusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).expect("init broker");
        broker.register_tenant(tenant_a, "dom-a");
        broker.register_tenant(tenant_b, "dom-b");
        prop_assert_eq!(broker.tenant_count(), 2);
        prop_assert_eq!(broker.in_domain_tenant_count(), 1);

        // Re-registering tenant_b into dom-a updates counts accurately.
        broker.register_tenant(tenant_b, "dom-a");
        prop_assert_eq!(broker.tenant_count(), 2);
        prop_assert_eq!(broker.in_domain_tenant_count(), 2);

        broker.grant(principal.clone(), tenant_a, initial_ops.iter().copied());
        broker.grant(principal.clone(), tenant_a, extra_ops.iter().copied());
        broker.grant(principal.clone(), tenant_b, [BucketOp::Get]);

        let mut expected: BTreeSet<BucketOp> = initial_ops.union(&extra_ops).copied().collect();
        let req_a = BrokerRequest::new(tenant_a, principal.clone());
        let req_b = BrokerRequest::new(tenant_b, principal.clone());

        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req_a, op).is_ok(), expected.contains(&op));
        }

        broker.revoke_ops(&principal, tenant_a, removed_ops.iter().copied());
        for op in &removed_ops {
            expected.remove(op);
        }
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req_a, op).is_ok(), expected.contains(&op));
        }

        // Pruning invariant: grant entry for tenant_a is removed iff remaining set is empty.
        let expected_entries = if expected.is_empty() { 1 } else { 2 };
        prop_assert_eq!(broker.grant_entry_count(), expected_entries);
        prop_assert!(broker.authorize(&req_b, BucketOp::Get).is_ok());

        broker.revoke(&principal, tenant_a);
        prop_assert_eq!(broker.grant_entry_count(), 1);
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req_a, op), Err(BrokerError::Unauthorized));
        }
        prop_assert!(broker.authorize(&req_b, BucketOp::Get).is_ok());
    }

    #[test]
    fn prop_authorized_crud_roundtrip_and_memory_storage_accounting(
        tenant in any::<TenantId>(),
        entries in proptest::collection::vec(
            (any::<[u8; 32]>(), proptest::collection::vec(any::<u8>(), 0..=96)),
            1..=12,
        ),
        delete_indices in proptest::collection::vec(0usize..12, 0..=6),
    ) {
        let bucket = BucketRef {
            bucket_id: "b-crud".to_owned(),
            trust_domain: "prod".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).expect("init broker");
        broker.register_tenant(tenant, "prod");
        broker.grant("writer", tenant, BucketOp::ALL);
        let req = BrokerRequest::new(tenant, "writer");

        let mut model: BTreeMap<ObjectKey, Vec<u8>> = BTreeMap::new();
        for (raw_key, payload) in &entries {
            let key = ObjectKey::from_bytes(*raw_key);
            broker
                .put(&req, key, payload.clone())
                .expect("authorized put succeeds");
            model.insert(key, payload.clone());

            prop_assert_eq!(broker.get(&req, &key).expect("get matches"), payload.clone());
            prop_assert_eq!(
                broker.head(&req, &key).expect("head matches"),
                u64::try_from(payload.len()).expect("len fits u64")
            );
        }

        // List returns keys in strict ascending order matching the model.
        let expected_keys: Vec<ObjectKey> = model.keys().copied().collect();
        prop_assert_eq!(broker.list(&req).expect("list succeeds"), expected_keys);
        prop_assert_eq!(broker.storage().len(), model.len());
        prop_assert_eq!(broker.storage().is_empty(), model.is_empty());
        prop_assert_eq!(
            broker.storage().total_bytes(),
            model.values().map(Vec::len).sum::<usize>()
        );

        // Delete selected keys and verify NotFound on second delete.
        for idx in delete_indices {
            let (raw_key, _) = &entries[idx % entries.len()];
            let key = ObjectKey::from_bytes(*raw_key);
            if model.remove(&key).is_some() {
                prop_assert_eq!(broker.delete(&req, &key), Ok(()));
                prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::NotFound));
                prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::NotFound));
                prop_assert_eq!(broker.head(&req, &key), Err(BrokerError::NotFound));
            } else {
                prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::NotFound));
            }
        }

        prop_assert_eq!(broker.storage().len(), model.len());
        prop_assert_eq!(
            broker.storage().total_bytes(),
            model.values().map(Vec::len).sum::<usize>()
        );
    }

    #[test]
    fn prop_multi_tenant_namespace_isolation(
        t1 in any::<TenantId>(),
        t2 in any::<TenantId>(),
        shared_key_bytes in any::<[u8; 32]>(),
        val_1 in proptest::collection::vec(any::<u8>(), 0..=48),
        val_2 in proptest::collection::vec(any::<u8>(), 0..=48),
    ) {
        prop_assume!(t1 != t2);

        let bucket = BucketRef {
            bucket_id: "b-iso".to_owned(),
            trust_domain: "shared".to_owned(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).expect("init broker");
        broker.register_tenant(t1, "shared");
        broker.register_tenant(t2, "shared");
        broker.grant("p1", t1, BucketOp::ALL);
        broker.grant("p2", t2, BucketOp::ALL);

        let r1 = BrokerRequest::new(t1, "p1");
        let r2 = BrokerRequest::new(t2, "p2");
        let cross_1_to_2 = BrokerRequest::new(t2, "p1");
        let cross_2_to_1 = BrokerRequest::new(t1, "p2");
        let key = ObjectKey::from_bytes(shared_key_bytes);

        broker.put(&r1, key, val_1.clone()).expect("t1 put");
        broker.put(&r2, key, val_2.clone()).expect("t2 put");

        // Same key in different tenants stays completely isolated.
        prop_assert_eq!(broker.get(&r1, &key).expect("t1 get"), val_1);
        prop_assert_eq!(broker.get(&r2, &key).expect("t2 get"), val_2.clone());
        prop_assert_eq!(broker.list(&r1).expect("t1 list"), vec![key]);
        prop_assert_eq!(broker.list(&r2).expect("t2 list"), vec![key]);

        // Deleting t1's key leaves t2's key intact.
        broker.delete(&r1, &key).expect("t1 delete");
        prop_assert_eq!(broker.get(&r1, &key), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.get(&r2, &key).expect("t2 still intact"), val_2);

        // Cross-tenant access is always refused.
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&cross_1_to_2, op), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.authorize(&cross_2_to_1, op), Err(BrokerError::Unauthorized));
        }
    }

    #[test]
    fn prop_storage_error_passthrough_and_op_metadata(
        tenant in any::<TenantId>(),
        key_bytes in any::<[u8; 32]>(),
        err_msg in "[a-z0-9 ]{1,32}",
    ) {
        // Verify BucketOp metadata invariants.
        let names: BTreeSet<&'static str> = BucketOp::ALL.iter().map(|op| op.as_str()).collect();
        prop_assert_eq!(names.len(), BucketOp::ALL.len());
        for op in BucketOp::ALL {
            let expected_mut = matches!(op, BucketOp::Put | BucketOp::Delete);
            prop_assert_eq!(op.is_mutating(), expected_mut);
        }

        let storage = CountingStorage {
            inner: MemoryStorage::new(),
            calls: 0,
            fail_with: Some(err_msg.clone()),
        };
        let bucket = BucketRef {
            bucket_id: "b-err".to_owned(),
            trust_domain: "prod".to_owned(),
            mode: TrustMode::Trusted,
        };
        let mut broker = BucketBroker::new(bucket, storage).expect("init broker");
        broker.register_tenant(tenant, "prod");
        broker.grant("ops", tenant, BucketOp::ALL);

        let key = ObjectKey::from_bytes(key_bytes);
        let auth_req = BrokerRequest::new(tenant, "ops");
        let unauth_req = BrokerRequest::new(tenant, "nobody");
        let expected_err = BrokerError::Storage(StorageError::Unavailable(err_msg));

        // Unauthorized call fails before touching failing storage.
        prop_assert_eq!(broker.get(&unauth_req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.storage().calls, 0);

        // Authorized calls pass through StorageError unchanged.
        prop_assert_eq!(broker.get(&auth_req, &key), Err(expected_err.clone()));
        prop_assert_eq!(broker.head(&auth_req, &key), Err(expected_err.clone()));
        prop_assert_eq!(broker.list(&auth_req), Err(expected_err.clone()));
        prop_assert_eq!(broker.put(&auth_req, key, Vec::new()), Err(expected_err.clone()));
        prop_assert_eq!(broker.delete(&auth_req, &key), Err(expected_err));
        prop_assert_eq!(broker.storage().calls, 5);
    }
}
