#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for `id_store::bucket_broker` (run 094907).
//!
//! Covers mandatory isolation validation, fail-closed trust-domain checks,
//! exact `(principal, tenant, op)` grant/revoke semantics, and cross-tenant
//! namespace isolation across brokered CRUD operations.

use std::collections::BTreeSet;

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use proptest::prelude::*;

fn ops_from_mask(mask: u8) -> Vec<BucketOp> {
    BucketOp::ALL
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| {
            if (mask & (1u8 << idx)) != 0 {
                Some(*op)
            } else {
                None
            }
        })
        .collect()
}

fn make_broker(bucket_id: &str, trust_domain: &str) -> BucketBroker<MemoryStorage> {
    let bucket = BucketRef {
        bucket_id: bucket_id.to_owned(),
        trust_domain: trust_domain.to_owned(),
        mode: TrustMode::BrokeredUntrusted,
    };
    BucketBroker::new(bucket, MemoryStorage::new()).unwrap()
}

proptest! {
    #[test]
    fn prop_missing_isolation_rejected_on_new_and_authorize(
        non_empty in "[a-z0-9_-]{1,16}",
        tenant in any::<u64>(),
    ) {
        let missing_bucket = BucketRef {
            bucket_id: String::new(),
            trust_domain: non_empty.clone(),
            mode: TrustMode::Trusted,
        };
        prop_assert_eq!(
            BucketBroker::new(missing_bucket, MemoryStorage::new()).unwrap_err(),
            BrokerError::MissingIsolation("bucket_id")
        );

        let missing_domain = BucketRef {
            bucket_id: non_empty.clone(),
            trust_domain: String::new(),
            mode: TrustMode::BrokeredUntrusted,
        };
        prop_assert_eq!(
            BucketBroker::new(missing_domain, MemoryStorage::new()).unwrap_err(),
            BrokerError::MissingIsolation("trust_domain")
        );

        let broker = make_broker(&non_empty, "domain-a");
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
    fn prop_foreign_or_unregistered_tenant_is_unauthorized_without_storage_mutation(
        unreg_tenant in any::<u64>(),
        foreign_tenant in any::<u64>(),
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(unreg_tenant != foreign_tenant);
        let mut broker = make_broker("bkt-1", "domain-a");
        broker.register_tenant(foreign_tenant, "domain-b");
        broker.grant("alice", unreg_tenant, BucketOp::ALL);
        broker.grant("alice", foreign_tenant, BucketOp::ALL);

        prop_assert_eq!(broker.tenant_count(), 1);
        prop_assert_eq!(broker.in_domain_tenant_count(), 0);

        let key = ObjectKey::from_bytes(key_bytes);
        for tenant in [unreg_tenant, foreign_tenant] {
            let req = BrokerRequest::new(tenant, "alice");
            prop_assert_eq!(broker.put(&req, key, payload.clone()), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.get(&req, &key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.head(&req, &key), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.list(&req), Err(BrokerError::Unauthorized));
            prop_assert_eq!(broker.delete(&req, &key), Err(BrokerError::Unauthorized));
        }

        prop_assert!(broker.storage().is_empty());
        prop_assert_eq!(broker.storage().total_bytes(), 0);
    }

    #[test]
    fn prop_grant_and_revoke_ops_enforce_exact_subset(
        tenant in any::<u64>(),
        grant_mask in 0u8..32u8,
        revoke_mask in 0u8..32u8,
    ) {
        let mut broker = make_broker("bkt-2", "domain-a");
        broker.register_tenant(tenant, "domain-a");
        let granted: BTreeSet<BucketOp> = ops_from_mask(grant_mask).into_iter().collect();
        broker.grant("bob", tenant, granted.iter().copied());

        let req = BrokerRequest::new(tenant, "bob");
        for op in BucketOp::ALL {
            if granted.contains(&op) {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }

        let revoked: BTreeSet<BucketOp> = ops_from_mask(revoke_mask).into_iter().collect();
        broker.revoke_ops("bob", tenant, revoked.iter().copied());

        let remaining: BTreeSet<BucketOp> = granted.difference(&revoked).copied().collect();
        for op in BucketOp::ALL {
            if remaining.contains(&op) {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }

        if remaining.is_empty() {
            prop_assert_eq!(broker.grant_entry_count(), 0);
        } else {
            prop_assert_eq!(broker.grant_entry_count(), 1);
            broker.revoke("bob", tenant);
            prop_assert_eq!(broker.grant_entry_count(), 0);
        }
    }

    #[test]
    fn prop_tenant_namespaces_are_isolated_across_crud(
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        key_bytes in any::<[u8; 32]>(),
        p1 in proptest::collection::vec(any::<u8>(), 0..128),
        p2 in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(t1 != t2);
        let mut broker = make_broker("bkt-3", "domain-a");
        broker.register_tenant(t1, "domain-a");
        broker.register_tenant(t2, "domain-a");
        broker.grant("p1", t1, BucketOp::ALL);
        broker.grant("p2", t2, BucketOp::ALL);

        let key = ObjectKey::from_bytes(key_bytes);
        let req1 = BrokerRequest::new(t1, "p1");
        let req2 = BrokerRequest::new(t2, "p2");

        broker.put(&req1, key, p1.clone()).unwrap();
        prop_assert_eq!(broker.get(&req2, &key), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.list(&req2).unwrap(), Vec::<ObjectKey>::new());

        broker.put(&req2, key, p2.clone()).unwrap();
        prop_assert_eq!(broker.get(&req1, &key).unwrap(), p1.clone());
        prop_assert_eq!(broker.head(&req1, &key).unwrap(), u64::try_from(p1.len()).unwrap());
        prop_assert_eq!(broker.get(&req2, &key).unwrap(), p2.clone());
        prop_assert_eq!(broker.head(&req2, &key).unwrap(), u64::try_from(p2.len()).unwrap());
        prop_assert_eq!(broker.list(&req1).unwrap(), vec![key]);
        prop_assert_eq!(broker.list(&req2).unwrap(), vec![key]);
        prop_assert_eq!(broker.storage().len(), 2);
        prop_assert_eq!(broker.storage().total_bytes(), p1.len() + p2.len());

        broker.delete(&req1, &key).unwrap();
        prop_assert_eq!(broker.get(&req1, &key), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.get(&req2, &key).unwrap(), p2);
        prop_assert_eq!(broker.storage().len(), 1);
    }
}

#[test]
fn bucket_op_metadata_and_mutating_classification_are_exact() {
    let names: BTreeSet<&'static str> = BucketOp::ALL.iter().map(|op| op.as_str()).collect();
    assert_eq!(names.len(), BucketOp::ALL.len());
    for op in BucketOp::ALL {
        let expected_mutating = matches!(op, BucketOp::Put | BucketOp::Delete);
        assert_eq!(op.is_mutating(), expected_mutating);
    }
}
