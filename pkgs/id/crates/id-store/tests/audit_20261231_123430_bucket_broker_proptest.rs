//! Property-based tests for `id_store::bucket_broker`:
//! `BucketOp` metadata, constructor isolation guards, trust-domain & missing-field
//! refusal with zero storage calls, grant/revoke/revoke_ops reference-model
//! equivalence (including empty-grant entry pinning), multi-tenant namespace
//! isolation, and `StorageError` passthrough (Refs #9136, #10168).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    ObjectStorage, StorageError, TrustMode,
};
use id_store::bucket_locator::TenantId;
use proptest::prelude::*;

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

#[derive(Debug)]
struct CountingStorage {
    inner: MemoryStorage,
    calls: Arc<AtomicUsize>,
    fail_unavailable: bool,
}

impl CountingStorage {
    fn new(fail_unavailable: bool) -> (Self, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            Self {
                inner: MemoryStorage::new(),
                calls: Arc::clone(&calls),
                fail_unavailable,
            },
            calls,
        )
    }
}

impl ObjectStorage for CountingStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_unavailable {
            return Err(StorageError::Unavailable("down".to_owned()));
        }
        self.inner.get(tenant, key)
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_unavailable {
            return Err(StorageError::Unavailable("down".to_owned()));
        }
        self.inner.head(tenant, key)
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_unavailable {
            return Err(StorageError::Unavailable("down".to_owned()));
        }
        self.inner.list(tenant)
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_unavailable {
            return Err(StorageError::Unavailable("down".to_owned()));
        }
        self.inner.put(tenant, key, bytes)
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_unavailable {
            return Err(StorageError::Unavailable("down".to_owned()));
        }
        self.inner.delete(tenant, key)
    }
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

fn trust_mode_strategy() -> impl Strategy<Value = TrustMode> {
    prop_oneof![Just(TrustMode::Trusted), Just(TrustMode::BrokeredUntrusted)]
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
    Revoke(String, TenantId),
    RevokeOps(String, TenantId, Vec<BucketOp>),
}

fn grant_action_strategy() -> impl Strategy<Value = GrantAction> {
    prop_oneof![
        (
            principal_strategy(),
            1u64..=3u64,
            proptest::collection::vec(bucket_op_strategy(), 0..=5),
        )
            .prop_map(|(p, t, ops)| GrantAction::Grant(p, t, ops)),
        (principal_strategy(), 1u64..=3u64).prop_map(|(p, t)| GrantAction::Revoke(p, t)),
        (
            principal_strategy(),
            1u64..=3u64,
            proptest::collection::vec(bucket_op_strategy(), 0..=5),
        )
            .prop_map(|(p, t, ops)| GrantAction::RevokeOps(p, t, ops)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_bucket_op_metadata_and_constructor_isolation(
        raw_key in any::<[u8; 32]>(),
        blank in Just(String::new()),
        valid_id in "[a-z][a-z0-9-]{1,8}",
        valid_domain in "[a-z][a-z0-9.]{1,8}",
        mode in trust_mode_strategy(),
    ) {
        let key = ObjectKey::from_bytes(raw_key);
        prop_assert_eq!(key.as_bytes(), &raw_key);

        let mut names = BTreeSet::new();
        for op in BucketOp::ALL {
            let label = op.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(names.insert(label));
            let expected_mutating = matches!(op, BucketOp::Put | BucketOp::Delete);
            prop_assert_eq!(op.is_mutating(), expected_mutating);
        }
        prop_assert_eq!(names.len(), 5);

        let bad_bucket = BucketRef {
            bucket_id: blank.clone(),
            trust_domain: valid_domain.clone(),
            mode,
        };
        prop_assert!(matches!(
            BucketBroker::new(bad_bucket, MemoryStorage::new()),
            Err(BrokerError::MissingIsolation(_))
        ));

        let bad_domain = BucketRef {
            bucket_id: valid_id.clone(),
            trust_domain: blank,
            mode,
        };
        prop_assert!(matches!(
            BucketBroker::new(bad_domain, MemoryStorage::new()),
            Err(BrokerError::MissingIsolation(_))
        ));

        let good_ref = BucketRef {
            bucket_id: valid_id,
            trust_domain: valid_domain,
            mode,
        };
        let broker = BucketBroker::new(good_ref.clone(), MemoryStorage::new()).map_err(err_case)?;
        prop_assert_eq!(broker.bucket(), &good_ref);
    }

    #[test]
    fn prop_missing_isolation_and_domain_boundary_refuse_before_storage(
        op in bucket_op_strategy(),
        tenant in 1u64..100u64,
        principal in principal_strategy(),
        blank in Just(String::new()),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let (storage, calls) = CountingStorage::new(false);
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "b1".to_owned(),
                trust_domain: "prod.local".to_owned(),
                mode: TrustMode::BrokeredUntrusted,
            },
            storage,
        )
        .map_err(err_case)?;

        // Register tenant in a DIFFERENT trust domain and grant all ops.
        broker.register_tenant(tenant, "other.local");
        broker.grant(principal.clone(), tenant, BucketOp::ALL);
        prop_assert_eq!(broker.tenant_count(), 1);
        prop_assert_eq!(broker.in_domain_tenant_count(), 0);

        let key = ObjectKey::from_bytes(key_bytes);

        // Missing tenant -> MissingIsolation, 0 storage calls.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some(principal.clone()),
        };
        prop_assert!(matches!(
            broker.authorize(&no_tenant, op),
            Err(BrokerError::MissingIsolation(_))
        ));

        // Missing or blank principal -> MissingIsolation, 0 storage calls.
        let blank_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(blank),
        };
        prop_assert!(matches!(
            broker.authorize(&blank_principal, op),
            Err(BrokerError::MissingIsolation(_))
        ));

        // Wrong trust domain -> Unauthorized, 0 storage calls.
        let wrong_domain_req = BrokerRequest::new(tenant, principal.clone());
        prop_assert_eq!(broker.authorize(&wrong_domain_req, op), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.get(&wrong_domain_req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.head(&wrong_domain_req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.list(&wrong_domain_req), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.put(&wrong_domain_req, key, vec![1, 2]), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.delete(&wrong_domain_req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Unregistered tenant -> Unauthorized, 0 storage calls.
        let unreg_req = BrokerRequest::new(tenant.saturating_add(1), principal);
        prop_assert_eq!(broker.authorize(&unreg_req, op), Err(BrokerError::Unauthorized));
        prop_assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn prop_grant_revoke_matrix_matches_model_and_pins_empty_grant(
        actions in proptest::collection::vec(grant_action_strategy(), 1..30)
    ) {
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "b-grants".to_owned(),
                trust_domain: "dom".to_owned(),
                mode: TrustMode::Trusted,
            },
            MemoryStorage::new(),
        )
        .map_err(err_case)?;

        for tenant in 1u64..=3u64 {
            broker.register_tenant(tenant, "dom");
        }

        // Reference model mirrors exact BTreeMap entry lifecycle (including empty BTreeSet on grant([])).
        let mut model: BTreeMap<(String, TenantId), BTreeSet<BucketOp>> = BTreeMap::new();

        for action in actions {
            match action {
                GrantAction::Grant(p, t, ops) => {
                    broker.grant(p.clone(), t, ops.iter().copied());
                    model.entry((p, t)).or_default().extend(ops);
                }
                GrantAction::Revoke(p, t) => {
                    broker.revoke(&p, t);
                    model.remove(&(p, t));
                }
                GrantAction::RevokeOps(p, t, ops) => {
                    broker.revoke_ops(&p, t, ops.iter().copied());
                    let key = (p, t);
                    if let Some(entry) = model.get_mut(&key) {
                        for op in ops {
                            entry.remove(&op);
                        }
                        if entry.is_empty() {
                            model.remove(&key);
                        }
                    }
                }
            }
            prop_assert_eq!(broker.grant_entry_count(), model.len());
            for p in ["alice", "bob", "carol"] {
                for t in 1u64..=3u64 {
                    let req = BrokerRequest::new(t, p);
                    for op in BucketOp::ALL {
                        let expected_ok = model
                            .get(&(p.to_owned(), t))
                            .is_some_and(|set| set.contains(&op));
                        let actual = broker.authorize(&req, op);
                        if expected_ok {
                            prop_assert_eq!(actual, Ok(t));
                        } else {
                            prop_assert_eq!(actual, Err(BrokerError::Unauthorized));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_multi_tenant_namespace_isolation_and_roundtrip(
        entries_a in proptest::collection::btree_map(any::<u8>(), proptest::collection::vec(any::<u8>(), 0..32), 1..8),
        entries_b in proptest::collection::btree_map(any::<u8>(), proptest::collection::vec(any::<u8>(), 0..32), 1..8),
    ) {
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "b-iso".to_owned(),
                trust_domain: "dom".to_owned(),
                mode: TrustMode::BrokeredUntrusted,
            },
            MemoryStorage::new(),
        )
        .map_err(err_case)?;

        broker.register_tenant(1, "dom");
        broker.register_tenant(2, "dom");
        broker.grant("svc-a", 1, BucketOp::ALL);
        broker.grant("svc-b", 2, BucketOp::ALL);

        let req_a = BrokerRequest::new(1, "svc-a");
        let req_b = BrokerRequest::new(2, "svc-b");

        for (&kbyte, payload) in &entries_a {
            let key = ObjectKey::from_bytes([kbyte; 32]);
            broker.put(&req_a, key, payload.clone()).map_err(err_case)?;
        }
        for (&kbyte, payload) in &entries_b {
            let key = ObjectKey::from_bytes([kbyte; 32]);
            broker.put(&req_b, key, payload.clone()).map_err(err_case)?;
        }

        // Verify tenant A's reads/heads/lists match entries_a even when keys collide with tenant B.
        let mut expected_keys_a = Vec::new();
        for (&kbyte, payload) in &entries_a {
            let key = ObjectKey::from_bytes([kbyte; 32]);
            expected_keys_a.push(key);
            prop_assert_eq!(broker.get(&req_a, &key).map_err(err_case)?, payload.clone());
            prop_assert_eq!(
                broker.head(&req_a, &key).map_err(err_case)?,
                u64::try_from(payload.len()).map_err(err_case)?
            );
        }
        prop_assert_eq!(broker.list(&req_a).map_err(err_case)?, expected_keys_a);

        // Total bytes equals sum across both tenants.
        let sum_a: usize = entries_a.values().map(Vec::len).sum();
        let sum_b: usize = entries_b.values().map(Vec::len).sum();
        prop_assert_eq!(broker.storage().total_bytes(), sum_a + sum_b);
        prop_assert_eq!(broker.storage().len(), entries_a.len() + entries_b.len());

        // Deleting all of tenant A leaves tenant B intact.
        for &kbyte in entries_a.keys() {
            let key = ObjectKey::from_bytes([kbyte; 32]);
            broker.delete(&req_a, &key).map_err(err_case)?;
            prop_assert_eq!(broker.delete(&req_a, &key), Err(BrokerError::NotFound));
            prop_assert_eq!(broker.get(&req_a, &key), Err(BrokerError::NotFound));
        }
        for (&kbyte, payload) in &entries_b {
            let key = ObjectKey::from_bytes([kbyte; 32]);
            prop_assert_eq!(broker.get(&req_b, &key).map_err(err_case)?, payload.clone());
        }
        prop_assert_eq!(broker.storage().len(), entries_b.len());
    }

    #[test]
    fn prop_storage_error_passthrough_only_when_authorized(
        key_bytes in any::<[u8; 32]>(),
        authorized in any::<bool>(),
    ) {
        let (storage, calls) = CountingStorage::new(true);
        let mut broker = BucketBroker::new(
            BucketRef {
                bucket_id: "b-err".to_owned(),
                trust_domain: "dom".to_owned(),
                mode: TrustMode::Trusted,
            },
            storage,
        )
        .map_err(err_case)?;
        broker.register_tenant(7, "dom");
        if authorized {
            broker.grant("svc", 7, BucketOp::ALL);
        }
        let req = BrokerRequest::new(7, "svc");
        let key = ObjectKey::from_bytes(key_bytes);

        let get_res = broker.get(&req, &key);
        let head_res = broker.head(&req, &key);
        let list_res = broker.list(&req);
        let put_res = broker.put(&req, key, vec![42]);
        let del_res = broker.delete(&req, &key);

        if authorized {
            prop_assert!(matches!(get_res, Err(BrokerError::Storage(StorageError::Unavailable(_)))));
            prop_assert!(matches!(head_res, Err(BrokerError::Storage(StorageError::Unavailable(_)))));
            prop_assert!(matches!(list_res, Err(BrokerError::Storage(StorageError::Unavailable(_)))));
            prop_assert!(matches!(put_res, Err(BrokerError::Storage(StorageError::Unavailable(_)))));
            prop_assert!(matches!(del_res, Err(BrokerError::Storage(StorageError::Unavailable(_)))));
            prop_assert_eq!(calls.load(Ordering::SeqCst), 5);
        } else {
            prop_assert_eq!(get_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(head_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(list_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(put_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(del_res, Err(BrokerError::Unauthorized));
            prop_assert_eq!(calls.load(Ordering::SeqCst), 0);
        }
    }
}
