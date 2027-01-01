//! Property-based audit tests for `id_store::bucket_broker`.
//!
//! Covers:
//! - Mandatory isolation checks in `BucketBroker::new` and `BucketBroker::authorize`
//! - Pre-storage authorization guarantee (refused requests never reach `ObjectStorage`)
//! - Fine-grained `grant`, `revoke_ops`, and `revoke` algebra + observability counts
//! - Multi-tenant namespace isolation, CRUD round-trips, and `MemoryStorage` accounting
//! - `StorageError` propagation only after authorization succeeds
//! - `BucketOp` and `ObjectKey` invariants
//!
//! Refs #10168, #9136, #4405.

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
}

impl ObjectStorage for CountingStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        self.inner.get(tenant, key)
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        self.inner.head(tenant, key)
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        self.inner.list(tenant)
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.calls = self.calls.saturating_add(1);
        self.inner.put(tenant, key, bytes)
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        self.calls = self.calls.saturating_add(1);
        self.inner.delete(tenant, key)
    }
}

#[derive(Debug)]
struct FailingStorage {
    reason: String,
    calls: usize,
}

impl ObjectStorage for FailingStorage {
    fn get(
        &mut self,
        _tenant: TenantId,
        _key: &ObjectKey,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        Err(StorageError::Unavailable(self.reason.clone()))
    }

    fn head(&mut self, _tenant: TenantId, _key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        Err(StorageError::Unavailable(self.reason.clone()))
    }

    fn list(&mut self, _tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        self.calls = self.calls.saturating_add(1);
        Err(StorageError::Unavailable(self.reason.clone()))
    }

    fn put(
        &mut self,
        _tenant: TenantId,
        _key: ObjectKey,
        _bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.calls = self.calls.saturating_add(1);
        Err(StorageError::Unavailable(self.reason.clone()))
    }

    fn delete(&mut self, _tenant: TenantId, _key: &ObjectKey) -> Result<bool, StorageError> {
        self.calls = self.calls.saturating_add(1);
        Err(StorageError::Unavailable(self.reason.clone()))
    }
}

fn arb_trust_mode() -> impl Strategy<Value = TrustMode> {
    prop_oneof![Just(TrustMode::Trusted), Just(TrustMode::BrokeredUntrusted)]
}

fn arb_bucket_op() -> impl Strategy<Value = BucketOp> {
    prop_oneof![
        Just(BucketOp::Get),
        Just(BucketOp::List),
        Just(BucketOp::Head),
        Just(BucketOp::Put),
        Just(BucketOp::Delete),
    ]
}

fn arb_op_set() -> impl Strategy<Value = BTreeSet<BucketOp>> {
    prop::collection::btree_set(arb_bucket_op(), 0..=5)
}

fn arb_object_key() -> impl Strategy<Value = ObjectKey> {
    any::<[u8; 32]>().prop_map(ObjectKey::from_bytes)
}

fn valid_bucket(bucket_id: &str, trust_domain: &str, mode: TrustMode) -> BucketRef {
    BucketRef {
        bucket_id: bucket_id.to_owned(),
        trust_domain: trust_domain.to_owned(),
        mode,
    }
}

proptest! {
    #[test]
    fn prop_bucket_broker_new_enforces_mandatory_isolation(
        bucket_id in "[a-z0-9_-]{0,16}",
        trust_domain in "[a-z0-9_-]{0,16}",
        mode in arb_trust_mode(),
    ) {
        let cfg = BucketRef {
            bucket_id: bucket_id.clone(),
            trust_domain: trust_domain.clone(),
            mode,
        };
        let res = BucketBroker::new(cfg.clone(), MemoryStorage::new());
        if bucket_id.is_empty() {
            prop_assert_eq!(res.err(), Some(BrokerError::MissingIsolation("bucket_id")));
        } else if trust_domain.is_empty() {
            prop_assert_eq!(res.err(), Some(BrokerError::MissingIsolation("trust_domain")));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(broker) = res {
                prop_assert_eq!(broker.bucket(), &cfg);
                let desc = broker.descriptor();
                prop_assert_eq!(desc.kind, PortKind::ObjectBucket);
                prop_assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
                prop_assert_eq!(&desc.resource_id, &bucket_id);
                prop_assert_eq!(&desc.scope, &trust_domain);
                prop_assert_eq!(broker.tenant_count(), 0);
                prop_assert_eq!(broker.in_domain_tenant_count(), 0);
                prop_assert_eq!(broker.grant_entry_count(), 0);
            }
        }
    }

    #[test]
    fn prop_authorize_enforces_isolation_domain_and_op_grants(
        tenant_in in any::<TenantId>(),
        tenant_other_domain in any::<TenantId>(),
        tenant_unknown in any::<TenantId>(),
        principal in "[a-z]{1,10}",
        granted_ops in arb_op_set(),
    ) {
        prop_assume!(tenant_in != tenant_other_domain);
        prop_assume!(tenant_in != tenant_unknown);
        prop_assume!(tenant_other_domain != tenant_unknown);

        let Ok(mut broker) = BucketBroker::new(
            valid_bucket("bkt-auth", "domain-a", TrustMode::BrokeredUntrusted),
            MemoryStorage::new(),
        ) else {
            prop_assert!(false, "valid bucket must construct");
            return Ok(());
        };

        broker.register_tenant(tenant_in, "domain-a");
        broker.register_tenant(tenant_other_domain, "domain-b");
        prop_assert_eq!(broker.tenant_count(), 2);
        prop_assert_eq!(broker.in_domain_tenant_count(), 1);

        // Grant ops on all three tenants to prove domain registration still gates access.
        if !granted_ops.is_empty() {
            broker.grant(&principal, tenant_in, granted_ops.iter().copied());
            broker.grant(&principal, tenant_other_domain, granted_ops.iter().copied());
            broker.grant(&principal, tenant_unknown, granted_ops.iter().copied());
        }

        // Missing tenant -> MissingIsolation("tenant") for every op.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some(principal.clone()),
        };
        for op in BucketOp::ALL {
            prop_assert_eq!(
                broker.authorize(&no_tenant, op),
                Err(BrokerError::MissingIsolation("tenant"))
            );
        }

        // Missing or empty principal -> MissingIsolation("principal") for every op.
        for bad_principal in [None, Some(String::new())] {
            let req = BrokerRequest {
                tenant: Some(tenant_in),
                principal: bad_principal,
            };
            for op in BucketOp::ALL {
                prop_assert_eq!(
                    broker.authorize(&req, op),
                    Err(BrokerError::MissingIsolation("principal"))
                );
            }
        }

        // Other-domain and unknown tenants answer identically with Unauthorized.
        let req_other = BrokerRequest::new(tenant_other_domain, principal.clone());
        let req_unknown = BrokerRequest::new(tenant_unknown, principal.clone());
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req_other, op), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.authorize(&req_unknown, op), Err(BrokerError::Unauthorized));
        }

        // In-domain tenant authorizes strictly the granted subset.
        let req_in = BrokerRequest::new(tenant_in, principal);
        for op in BucketOp::ALL {
            if granted_ops.contains(&op) {
                prop_assert_eq!(broker.authorize(&req_in, op), Ok(tenant_in));
            } else {
                prop_assert_eq!(broker.authorize(&req_in, op), Err(BrokerError::Unauthorized));
            }
        }
    }

    #[test]
    fn prop_refused_requests_never_touch_storage(
        tenant in any::<TenantId>(),
        principal in "[a-z]{1,8}",
        key in arb_object_key(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        registered_in_domain in any::<bool>(),
    ) {
        let Ok(mut broker) = BucketBroker::new(
            valid_bucket("bkt-guard", "dom-prod", TrustMode::BrokeredUntrusted),
            CountingStorage::default(),
        ) else {
            prop_assert!(false, "valid bucket must construct");
            return Ok(());
        };

        if registered_in_domain {
            broker.register_tenant(tenant, "dom-prod");
        } else {
            broker.register_tenant(tenant, "dom-other");
        }

        // No grants have been issued; every operation must fail with Unauthorized
        // without calling the underlying storage.
        let req = BrokerRequest::new(tenant, principal);
        prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.head(&req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.list(&req), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.put(&req, key, payload), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.storage().calls, 0);
        prop_assert!(broker.storage().inner.is_empty());
    }

    #[test]
    fn prop_grant_revoke_and_revoke_ops_algebra(
        tenant in any::<TenantId>(),
        principal in "[a-z]{1,8}",
        initial in arb_op_set(),
        to_revoke in arb_op_set(),
    ) {
        let Ok(mut broker) = BucketBroker::new(
            valid_bucket("bkt-grants", "dom-g", TrustMode::Trusted),
            MemoryStorage::new(),
        ) else {
            prop_assert!(false, "valid bucket must construct");
            return Ok(());
        };
        broker.register_tenant(tenant, "dom-g");

        if !initial.is_empty() {
            broker.grant(&principal, tenant, initial.iter().copied());
            prop_assert_eq!(broker.grant_entry_count(), 1);
        }

        broker.revoke_ops(&principal, tenant, to_revoke.iter().copied());
        let expected: BTreeSet<BucketOp> = initial.difference(&to_revoke).copied().collect();
        prop_assert_eq!(broker.grant_entry_count(), usize::from(!expected.is_empty()));

        let req = BrokerRequest::new(tenant, principal.clone());
        for op in BucketOp::ALL {
            if expected.contains(&op) {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }

        broker.revoke(&principal, tenant);
        prop_assert_eq!(broker.grant_entry_count(), 0);
        for op in BucketOp::ALL {
            prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
        }
    }

    #[test]
    fn prop_tenant_namespace_isolation_and_crud_roundtrip(
        t1 in any::<TenantId>(),
        t2 in any::<TenantId>(),
        t1_items in prop::collection::vec((arb_object_key(), prop::collection::vec(any::<u8>(), 0..32)), 1..6),
        t2_items in prop::collection::vec((arb_object_key(), prop::collection::vec(any::<u8>(), 0..32)), 1..6),
    ) {
        prop_assume!(t1 != t2);

        let Ok(mut broker) = BucketBroker::new(
            valid_bucket("bkt-crud", "dom-main", TrustMode::BrokeredUntrusted),
            MemoryStorage::new(),
        ) else {
            prop_assert!(false, "valid bucket must construct");
            return Ok(());
        };
        broker.register_tenant(t1, "dom-main");
        broker.register_tenant(t2, "dom-main");
        broker.grant("p1", t1, BucketOp::ALL);
        broker.grant("p2", t2, BucketOp::ALL);

        let r1 = BrokerRequest::new(t1, "p1");
        let r2 = BrokerRequest::new(t2, "p2");

        let mut model1: BTreeMap<ObjectKey, Vec<u8>> = BTreeMap::new();
        let mut model2: BTreeMap<ObjectKey, Vec<u8>> = BTreeMap::new();

        for (k, v) in t1_items {
            prop_assert_eq!(broker.put(&r1, k, v.clone()), Ok(()));
            model1.insert(k, v);
        }
        for (k, v) in t2_items {
            prop_assert_eq!(broker.put(&r2, k, v.clone()), Ok(()));
            model2.insert(k, v);
        }

        // List returns strictly ascending keys for each tenant independently.
        let expected_k1: Vec<ObjectKey> = model1.keys().copied().collect();
        let expected_k2: Vec<ObjectKey> = model2.keys().copied().collect();
        prop_assert_eq!(broker.list(&r1), Ok(expected_k1));
        prop_assert_eq!(broker.list(&r2), Ok(expected_k2));

        // Accounting matches sum across both namespaces.
        let total_objects = model1.len() + model2.len();
        let total_bytes: usize = model1.values().map(Vec::len).sum::<usize>()
            + model2.values().map(Vec::len).sum::<usize>();
        prop_assert_eq!(broker.storage().len(), total_objects);
        prop_assert_eq!(broker.storage().total_bytes(), total_bytes);

        // Get and head match for t1, and keys unique to t1 are NotFound in t2.
        for (k, v) in &model1 {
            prop_assert_eq!(broker.get(&r1, k), Ok(v.clone()));
            let expected_len = u64::try_from(v.len()).unwrap_or(u64::MAX);
            prop_assert_eq!(broker.head(&r1, k), Ok(expected_len));
            if !model2.contains_key(k) {
                prop_assert_eq!(broker.get(&r2, k), Err(BrokerError::NotFound));
                prop_assert_eq!(broker.head(&r2, k), Err(BrokerError::NotFound));
            }
        }

        // Deleting all t1 keys removes them without affecting t2.
        for k in model1.keys() {
            prop_assert_eq!(broker.delete(&r1, k), Ok(()));
            prop_assert_eq!(broker.delete(&r1, k), Err(BrokerError::NotFound));
        }
        prop_assert_eq!(broker.list(&r1), Ok(Vec::new()));
        let remaining_k2: Vec<ObjectKey> = model2.keys().copied().collect();
        prop_assert_eq!(broker.list(&r2), Ok(remaining_k2));
        prop_assert_eq!(broker.storage().len(), model2.len());
    }

    #[test]
    fn prop_storage_errors_propagate_only_when_authorized(
        tenant in any::<TenantId>(),
        principal in "[a-z]{1,8}",
        reason in "[a-z0-9 _-]{1,20}",
        key in arb_object_key(),
        payload in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let Ok(mut broker) = BucketBroker::new(
            valid_bucket("bkt-err", "dom-err", TrustMode::BrokeredUntrusted),
            FailingStorage {
                reason: reason.clone(),
                calls: 0,
            },
        ) else {
            prop_assert!(false, "valid bucket must construct");
            return Ok(());
        };
        broker.register_tenant(tenant, "dom-err");
        let req = BrokerRequest::new(tenant, principal.clone());

        // Unauthorized before grant: zero storage calls.
        prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::Unauthorized));
        prop_assert_eq!(broker.storage().calls, 0);

        // Authorized after grant: StorageError propagates unchanged for all 5 ops.
        broker.grant(principal, tenant, BucketOp::ALL);
        // Each op returns its own payload type on current production
        // (get Vec<u8>, head u64, list Vec<ObjectKey>, put/delete ()),
        // so the shared error is materialised per op.
        let storage_err = || BrokerError::Storage(StorageError::Unavailable(reason.clone()));
        prop_assert_eq!(broker.get(&req, &key), Err(storage_err()));
        prop_assert_eq!(broker.head(&req, &key), Err(storage_err()));
        prop_assert_eq!(broker.list(&req), Err(storage_err()));
        prop_assert_eq!(broker.put(&req, key, payload), Err(storage_err()));
        prop_assert_eq!(broker.delete(&req, &key), Err(storage_err()));
        prop_assert_eq!(broker.storage().calls, 5);
    }

    #[test]
    fn prop_bucket_op_and_object_key_invariants(
        raw_a in any::<[u8; 32]>(),
        raw_b in any::<[u8; 32]>(),
    ) {
        let names: BTreeSet<&str> = BucketOp::ALL.iter().map(|op| op.as_str()).collect();
        prop_assert_eq!(names.len(), BucketOp::ALL.len());
        for op in BucketOp::ALL {
            prop_assert!(!op.as_str().is_empty());
            prop_assert_eq!(op.is_mutating(), matches!(op, BucketOp::Put | BucketOp::Delete));
        }

        let ka = ObjectKey::from_bytes(raw_a);
        let kb = ObjectKey::from_bytes(raw_b);
        prop_assert_eq!(ka.as_bytes(), &raw_a);
        prop_assert_eq!(ka.cmp(&kb), raw_a.cmp(&raw_b));
    }
}
