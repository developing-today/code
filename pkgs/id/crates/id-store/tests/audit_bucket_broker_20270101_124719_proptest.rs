//! Additive property-based audit test suite for `id_store::bucket_broker`.
//!
//! Covers:
//! - grant / `revoke` / `revoke_ops` state-machine algebra and `grant_entry_count` invariants
//! - tenant trust-domain migration and `tenant_count` / `in_domain_tenant_count` invariants
//! - `ObjectKey` and `MemoryStorage::list` boundary isolation (`[0; 32]`, `[u8::MAX; 32]`, `u64::MAX`)
//! - mandatory-isolation check precedence (`bucket_id`, `trust_domain`, `tenant`, `principal`)
//! - CRUD round-trips, overwrite accounting (`len`, `is_empty`, `total_bytes`), and delete `NotFound`
//! - `StorageError::Unavailable` passthrough strictly after authorization
//!
//! Refs #10168, #9136, #4405

use std::collections::{BTreeMap, BTreeSet};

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
    fn new(fail_with: Option<String>) -> Self {
        Self {
            inner: MemoryStorage::new(),
            calls: 0,
            fail_with,
        }
    }

    fn record_and_check(&mut self) -> Result<(), StorageError> {
        self.calls = self.calls.saturating_add(1);
        if let Some(ref why) = self.fail_with {
            return Err(StorageError::Unavailable(why.clone()));
        }
        Ok(())
    }
}

impl ObjectStorage for CountingStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.record_and_check()?;
        self.inner.get(tenant, key)
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.record_and_check()?;
        self.inner.head(tenant, key)
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.record_and_check()?;
        self.inner.list(tenant)
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.record_and_check()?;
        self.inner.put(tenant, key, bytes)
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        self.record_and_check()?;
        self.inner.delete(tenant, key)
    }
}

fn valid_bucket(mode: TrustMode) -> BucketRef {
    BucketRef {
        bucket_id: "shared-audit".to_owned(),
        trust_domain: "domain-a".to_owned(),
        mode,
    }
}

fn trust_mode_strategy() -> impl Strategy<Value = TrustMode> {
    prop_oneof![Just(TrustMode::Trusted), Just(TrustMode::BrokeredUntrusted)]
}

fn bucket_op_strategy() -> impl Strategy<Value = BucketOp> {
    prop_oneof![
        Just(BucketOp::Get),
        Just(BucketOp::List),
        Just(BucketOp::Head),
        Just(BucketOp::Put),
        Just(BucketOp::Delete),
    ]
}

fn tenant_boundary_strategy() -> impl Strategy<Value = TenantId> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX.saturating_sub(1)),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn principal_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alice".to_owned()),
        Just("bob".to_owned()),
        Just("carol".to_owned()),
    ]
}

#[derive(Clone, Debug)]
enum GrantAction {
    Grant(String, TenantId, Vec<BucketOp>),
    RevokeOps(String, TenantId, Vec<BucketOp>),
    RevokeAll(String, TenantId),
}

fn grant_action_strategy() -> impl Strategy<Value = GrantAction> {
    prop_oneof![
        (
            principal_strategy(),
            0u64..3u64,
            prop::collection::vec(bucket_op_strategy(), 1..6),
        )
            .prop_map(|(p, t, ops)| GrantAction::Grant(p, t, ops)),
        (
            principal_strategy(),
            0u64..3u64,
            prop::collection::vec(bucket_op_strategy(), 0..6),
        )
            .prop_map(|(p, t, ops)| GrantAction::RevokeOps(p, t, ops)),
        (principal_strategy(), 0u64..3u64).prop_map(|(p, t)| GrantAction::RevokeAll(p, t)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn grant_and_revoke_ops_algebra_and_entry_count_invariants(
        mode in trust_mode_strategy(),
        actions in prop::collection::vec(grant_action_strategy(), 0..30),
    ) {
        let broker_res = BucketBroker::new(valid_bucket(mode), CountingStorage::new(None));
        prop_assert!(broker_res.is_ok());
        if let Ok(mut broker) = broker_res {
            for t in 0u64..3u64 {
                broker.register_tenant(t, "domain-a");
            }
            let mut model: BTreeMap<(String, TenantId), BTreeSet<BucketOp>> = BTreeMap::new();

            for action in actions {
                match action {
                    GrantAction::Grant(p, t, ops) => {
                        broker.grant(p.clone(), t, ops.clone());
                        model.entry((p, t)).or_default().extend(ops);
                    }
                    GrantAction::RevokeOps(p, t, ops) => {
                        broker.revoke_ops(&p, t, ops.clone());
                        let key = (p, t);
                        let empty = if let Some(entry) = model.get_mut(&key) {
                            for op in ops {
                                entry.remove(&op);
                            }
                            entry.is_empty()
                        } else {
                            false
                        };
                        if empty {
                            model.remove(&key);
                        }
                    }
                    GrantAction::RevokeAll(p, t) => {
                        broker.revoke(&p, t);
                        model.remove(&(p, t));
                    }
                }
                prop_assert_eq!(broker.grant_entry_count(), model.len());
            }

            for p in ["alice", "bob", "carol"] {
                for t in 0u64..3u64 {
                    let req = BrokerRequest::new(t, p);
                    for op in BucketOp::ALL {
                        let expected = model
                            .get(&(p.to_owned(), t))
                            .is_some_and(|ops| ops.contains(&op));
                        let actual = broker.authorize(&req, op);
                        if expected {
                            prop_assert_eq!(actual, Ok(t));
                        } else {
                            prop_assert_eq!(actual, Err(BrokerError::Unauthorized));
                        }
                    }
                }
            }
            prop_assert_eq!(broker.storage().calls, 0);
        }
    }

    #[test]
    fn register_tenant_domain_migration_and_counts(
        mode in trust_mode_strategy(),
        tenants in prop::collection::vec((0u64..8u64, any::<bool>()), 0..24),
        op in bucket_op_strategy(),
    ) {
        let broker_res = BucketBroker::new(valid_bucket(mode), CountingStorage::new(None));
        prop_assert!(broker_res.is_ok());
        if let Ok(mut broker) = broker_res {
            let mut model: BTreeMap<TenantId, bool> = BTreeMap::new();
            for (t, in_domain) in tenants {
                let domain = if in_domain { "domain-a" } else { "domain-b" };
                broker.register_tenant(t, domain);
                broker.grant("alice", t, [op]);
                model.insert(t, in_domain);

                let expected_in_domain = model.values().filter(|flag| **flag).count();
                prop_assert_eq!(broker.tenant_count(), model.len());
                prop_assert_eq!(broker.in_domain_tenant_count(), expected_in_domain);

                let req = BrokerRequest::new(t, "alice");
                if in_domain {
                    prop_assert_eq!(broker.authorize(&req, op), Ok(t));
                } else {
                    prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
                }
            }
            prop_assert_eq!(broker.storage().calls, 0);
        }
    }

    #[test]
    fn object_key_boundary_and_namespace_range_isolation(
        t_left in tenant_boundary_strategy(),
        t_right in tenant_boundary_strategy(),
        raw_a in any::<[u8; 32]>(),
        raw_b in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 0..32),
        payload_b in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(t_left != t_right);
        let broker_res = BucketBroker::new(valid_bucket(TrustMode::BrokeredUntrusted), CountingStorage::new(None));
        prop_assert!(broker_res.is_ok());
        if let Ok(mut broker) = broker_res {
            broker.register_tenant(t_left, "domain-a");
            broker.register_tenant(t_right, "domain-a");
            broker.grant("alice", t_left, BucketOp::ALL);
            broker.grant("bob", t_right, BucketOp::ALL);

            let req_left = BrokerRequest::new(t_left, "alice");
            let req_right = BrokerRequest::new(t_right, "bob");
            let min_key = ObjectKey::from_bytes([0u8; 32]);
            let max_key = ObjectKey::from_bytes([u8::MAX; 32]);
            let key_a = ObjectKey::from_bytes(raw_a);
            let key_b = ObjectKey::from_bytes(raw_b);

            prop_assert_eq!(key_a.as_bytes(), &raw_a);
            prop_assert_eq!(broker.put(&req_left, min_key, payload_a.clone()), Ok(()));
            prop_assert_eq!(broker.put(&req_left, max_key, payload_b.clone()), Ok(()));
            prop_assert_eq!(broker.put(&req_right, key_a, payload_a), Ok(()));
            prop_assert_eq!(broker.put(&req_right, key_b, payload_b), Ok(()));

            if let Ok(left_keys) = broker.list(&req_left) {
                prop_assert_eq!(left_keys, vec![min_key, max_key]);
            }
            if let Ok(right_keys) = broker.list(&req_right) {
                let mut expected = vec![key_a, key_b];
                expected.sort();
                expected.dedup();
                prop_assert_eq!(right_keys, expected);
            }
        }
    }

    #[test]
    fn missing_isolation_precedes_authorization_and_storage(
        mode in trust_mode_strategy(),
        op in bucket_op_strategy(),
        tenant in tenant_boundary_strategy(),
    ) {
        let empty_bucket = BucketRef {
            bucket_id: String::new(),
            trust_domain: "domain-a".to_owned(),
            mode,
        };
        prop_assert!(matches!(
            BucketBroker::new(empty_bucket, CountingStorage::new(None)),
            Err(BrokerError::MissingIsolation("bucket_id"))
        ));

        let empty_domain = BucketRef {
            bucket_id: "shared-audit".to_owned(),
            trust_domain: String::new(),
            mode,
        };
        prop_assert!(matches!(
            BucketBroker::new(empty_domain, CountingStorage::new(None)),
            Err(BrokerError::MissingIsolation("trust_domain"))
        ));

        if let Ok(broker) = BucketBroker::new(valid_bucket(mode), CountingStorage::new(None)) {
            let no_tenant = BrokerRequest {
                tenant: None,
                principal: None,
            };
            prop_assert_eq!(
                broker.authorize(&no_tenant, op),
                Err(BrokerError::MissingIsolation("tenant"))
            );

            let empty_principal = BrokerRequest {
                tenant: Some(tenant),
                principal: Some(String::new()),
            };
            prop_assert_eq!(
                broker.authorize(&empty_principal, op),
                Err(BrokerError::MissingIsolation("principal"))
            );
            prop_assert_eq!(broker.storage().calls, 0);
        }
    }

    #[test]
    fn authorized_crud_accounting_overwrite_and_delete_idempotence(
        tenant in tenant_boundary_strategy(),
        key_bytes in any::<[u8; 32]>(),
        first in prop::collection::vec(any::<u8>(), 0..64),
        second in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let broker_res = BucketBroker::new(valid_bucket(TrustMode::Trusted), CountingStorage::new(None));
        prop_assert!(broker_res.is_ok());
        if let Ok(mut broker) = broker_res {
            broker.register_tenant(tenant, "domain-a");
            broker.grant("alice", tenant, BucketOp::ALL);
            let req = BrokerRequest::new(tenant, "alice");
            let key = ObjectKey::from_bytes(key_bytes);

            prop_assert!(broker.storage().inner.is_empty());
            prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::NotFound));
            prop_assert_eq!(broker.head(&req, &key), Err(BrokerError::NotFound));
            prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::NotFound));

            prop_assert_eq!(broker.put(&req, key, first.clone()), Ok(()));
            prop_assert_eq!(broker.storage().inner.len(), 1);
            prop_assert_eq!(broker.storage().inner.total_bytes(), first.len());
            prop_assert_eq!(broker.get(&req, &key), Ok(first));

            prop_assert_eq!(broker.put(&req, key, second.clone()), Ok(()));
            prop_assert_eq!(broker.storage().inner.len(), 1);
            prop_assert_eq!(broker.storage().inner.total_bytes(), second.len());
            prop_assert_eq!(
                broker.head(&req, &key),
                Ok(u64::try_from(second.len()).unwrap_or(u64::MAX))
            );
            prop_assert_eq!(broker.get(&req, &key), Ok(second));

            prop_assert_eq!(broker.delete(&req, &key), Ok(()));
            prop_assert!(broker.storage().inner.is_empty());
            prop_assert_eq!(broker.storage().inner.total_bytes(), 0);
            prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::NotFound));
        }
    }

    #[test]
    fn storage_unavailable_error_propagates_only_after_authorization(
        tenant in tenant_boundary_strategy(),
        key_bytes in any::<[u8; 32]>(),
        op in bucket_op_strategy(),
        reason in "[a-z0-9-]{1,20}",
    ) {
        let storage = CountingStorage::new(Some(reason.clone()));
        let broker_res = BucketBroker::new(valid_bucket(TrustMode::BrokeredUntrusted), storage);
        prop_assert!(broker_res.is_ok());
        if let Ok(mut broker) = broker_res {
            broker.register_tenant(tenant, "domain-a");
            let req = BrokerRequest::new(tenant, "alice");
            let key = ObjectKey::from_bytes(key_bytes);

            let unauth_res = match op {
                BucketOp::Get => broker.get(&req, &key).map(|_| ()),
                BucketOp::Head => broker.head(&req, &key).map(|_| ()),
                BucketOp::List => broker.list(&req).map(|_| ()),
                BucketOp::Put => broker.put(&req, key, vec![1u8]),
                BucketOp::Delete => broker.delete(&req, &key),
            };
            prop_assert_eq!(unauth_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.storage().calls, 0);

            broker.grant("alice", tenant, [op]);
            let auth_res = match op {
                BucketOp::Get => broker.get(&req, &key).map(|_| ()),
                BucketOp::Head => broker.head(&req, &key).map(|_| ()),
                BucketOp::List => broker.list(&req).map(|_| ()),
                BucketOp::Put => broker.put(&req, key, vec![1u8]),
                BucketOp::Delete => broker.delete(&req, &key),
            };
            prop_assert_eq!(
                auth_res,
                Err(BrokerError::Storage(StorageError::Unavailable(reason)))
            );
            prop_assert_eq!(broker.storage().calls, 1);
        }
    }
}
