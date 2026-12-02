//! Shared-bucket broker authorization (slice C9136-02, issue #10168;
//! design part C §"#9136 shared bucket").
//!
//! Oracle: **invariant** — unauthorized cross-tenant get, list, head,
//! put and delete, and presence probes, all deny before the storage call.
//!
//! Verifier: generated tenant × principal × operation authorization
//! matrices, each checked exhaustively against an independent oracle,
//! over a fake storage that counts every call and records the namespace
//! it was asked to act in.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    ObjectStorage, StorageError, TrustMode,
};

const DOMAIN: &str = "domain-a";
const PRINCIPALS: [&str; 3] = ["alice", "bob", "carol"];
/// Tenants 1 and 2 are in the bucket's domain, 3 is in another domain,
/// 4 is never registered.
const TENANTS: [u64; 4] = [1, 2, 3, 4];

/// Storage that counts every call and records the tenant namespace each
/// call named.
#[derive(Debug, Default)]
struct Counting {
    inner: MemoryStorage,
    calls: Vec<u64>,
}

impl ObjectStorage for Counting {
    fn get(&mut self, tenant: u64, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        self.calls.push(tenant);
        self.inner.get(tenant, key)
    }
    fn head(&mut self, tenant: u64, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        self.calls.push(tenant);
        self.inner.head(tenant, key)
    }
    fn list(&mut self, tenant: u64) -> Result<Vec<ObjectKey>, StorageError> {
        self.calls.push(tenant);
        self.inner.list(tenant)
    }
    fn put(&mut self, tenant: u64, key: ObjectKey, bytes: Vec<u8>) -> Result<(), StorageError> {
        self.calls.push(tenant);
        self.inner.put(tenant, key, bytes)
    }
    fn delete(&mut self, tenant: u64, key: &ObjectKey) -> Result<bool, StorageError> {
        self.calls.push(tenant);
        self.inner.delete(tenant, key)
    }
}

fn bucket() -> BucketRef {
    BucketRef {
        bucket_id: "shared-1".into(),
        trust_domain: DOMAIN.into(),
        mode: TrustMode::BrokeredUntrusted,
    }
}

fn key(n: u8) -> ObjectKey {
    ObjectKey::from_bytes([n; 32])
}

/// Deterministic generator (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

type Grants = BTreeMap<(&'static str, u64), BTreeSet<BucketOp>>;

/// One generated matrix: a random op subset per (principal, tenant).
fn generate(rng: &mut Rng) -> Grants {
    let mut grants = Grants::new();
    for principal in PRINCIPALS {
        for tenant in TENANTS {
            let mask = rng.next();
            let ops: BTreeSet<_> = BucketOp::ALL
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, op)| *op)
                .collect();
            if !ops.is_empty() {
                grants.insert((principal, tenant), ops);
            }
        }
    }
    grants
}

/// The independent oracle.
fn allowed(grants: &Grants, principal: &str, tenant: u64, op: BucketOp) -> bool {
    matches!(tenant, 1 | 2)
        && grants
            .iter()
            .any(|((p, t), ops)| *p == principal && *t == tenant && ops.contains(&op))
}

/// A broker for `grants`, with one object seeded in each in-domain
/// tenant's namespace and in tenant 3's, written straight to storage.
fn broker_for(grants: &Grants) -> BucketBroker<Counting> {
    let mut storage = Counting::default();
    for tenant in [1, 2, 3] {
        storage
            .inner
            .put(tenant, key(tenant as u8), vec![tenant as u8; 4])
            .unwrap();
    }
    let mut broker = BucketBroker::new(bucket(), storage).unwrap();
    broker.register_tenant(1, DOMAIN);
    broker.register_tenant(2, DOMAIN);
    broker.register_tenant(3, "domain-b");
    for ((principal, tenant), ops) in grants {
        broker.grant(*principal, *tenant, ops.iter().copied());
    }
    broker
}

/// Run one operation, returning its result with the payload dropped.
fn run(
    broker: &mut BucketBroker<Counting>,
    request: &BrokerRequest,
    op: BucketOp,
    target: ObjectKey,
) -> Result<(), BrokerError> {
    match op {
        BucketOp::Get => broker.get(request, &target).map(drop),
        BucketOp::List => broker.list(request).map(drop),
        BucketOp::Head => broker.head(request, &target).map(drop),
        BucketOp::Put => broker.put(request, target, b"new".to_vec()),
        BucketOp::Delete => broker.delete(request, &target),
    }
}

#[test]
fn generated_matrices_deny_before_storage_and_allow_only_granted_operations() {
    let mut rng = Rng(0x10168);
    let mut denied = 0usize;
    let mut admitted = 0usize;
    for _ in 0..200 {
        let grants = generate(&mut rng);
        for principal in PRINCIPALS {
            for tenant in TENANTS {
                for op in BucketOp::ALL {
                    // Target every seeded key, so a cross-tenant key is
                    // tried against every namespace.
                    for target in [key(1), key(2), key(3), key(9)] {
                        let mut broker = broker_for(&grants);
                        let request = BrokerRequest::new(tenant, principal);
                        let before = broker.storage().inner.clone();
                        let result = run(&mut broker, &request, op, target);
                        let calls = &broker.storage().calls;
                        if allowed(&grants, principal, tenant, op) {
                            assert_ne!(result, Err(BrokerError::Unauthorized));
                            assert_eq!(calls, &vec![tenant], "one call, own namespace");
                            admitted += 1;
                        } else {
                            assert_eq!(
                                result,
                                Err(BrokerError::Unauthorized),
                                "{principal} {tenant} {}",
                                op.as_str()
                            );
                            assert!(calls.is_empty(), "denied before any storage call");
                            assert_eq!(
                                format!("{:?}", broker.storage().inner),
                                format!("{before:?}"),
                                "a denied request changes nothing"
                            );
                            denied += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(
        denied > 1000 && admitted > 1000,
        "{denied} denied, {admitted} admitted"
    );
}

#[test]
fn a_cross_tenant_key_never_addresses_the_other_tenants_object() {
    let mut grants = Grants::new();
    grants.insert(("alice", 1), BucketOp::ALL.into_iter().collect());
    let mut broker = broker_for(&grants);
    let alice = BrokerRequest::new(1, "alice");

    // Tenant 2's object is stored under key(2); in tenant 1's namespace
    // that key names nothing.
    assert_eq!(broker.get(&alice, &key(2)), Err(BrokerError::NotFound));
    assert_eq!(broker.head(&alice, &key(2)), Err(BrokerError::NotFound));
    assert_eq!(broker.delete(&alice, &key(2)), Err(BrokerError::NotFound));
    broker.put(&alice, key(2), b"mine".to_vec()).unwrap();
    assert_eq!(
        broker.storage().inner.clone().get(2, &key(2)).unwrap(),
        Some(vec![2; 4])
    );
    assert_eq!(broker.list(&alice).unwrap(), vec![key(1), key(2)]);
    assert!(broker.storage().calls.iter().all(|tenant| *tenant == 1));
}

#[test]
fn a_refused_presence_probe_answers_alike_for_present_and_absent_objects() {
    let mut grants = Grants::new();
    grants.insert(("bob", 2), BTreeSet::from([BucketOp::Get]));
    let mut broker = broker_for(&grants);
    let bob = BrokerRequest::new(2, "bob");
    let present = broker.head(&bob, &key(2));
    let absent = broker.head(&bob, &key(9));
    assert_eq!(present, Err(BrokerError::Unauthorized));
    assert_eq!(present, absent);
    // An unknown tenant and an out-of-domain tenant answer alike too.
    let foreign = broker.list(&BrokerRequest::new(3, "bob"));
    let unknown = broker.list(&BrokerRequest::new(4, "bob"));
    assert_eq!(foreign, Err(BrokerError::Unauthorized));
    assert_eq!(foreign, unknown);
    assert!(broker.storage().calls.is_empty());
}

#[test]
fn a_grant_in_another_trust_domain_authorizes_nothing() {
    let mut grants = Grants::new();
    grants.insert(("carol", 3), BucketOp::ALL.into_iter().collect());
    let mut broker = broker_for(&grants);
    for op in BucketOp::ALL {
        assert_eq!(
            run(&mut broker, &BrokerRequest::new(3, "carol"), op, key(3)),
            Err(BrokerError::Unauthorized),
            "{}",
            op.as_str()
        );
    }
    assert!(broker.storage().calls.is_empty());
}

#[test]
fn missing_isolation_is_refused_never_defaulted() {
    let empty_bucket = BucketRef {
        bucket_id: String::new(),
        ..bucket()
    };
    assert_eq!(
        BucketBroker::new(empty_bucket, MemoryStorage::new()).err(),
        Some(BrokerError::MissingIsolation("bucket_id"))
    );
    let empty_domain = BucketRef {
        trust_domain: String::new(),
        ..bucket()
    };
    assert_eq!(
        BucketBroker::new(empty_domain, MemoryStorage::new()).err(),
        Some(BrokerError::MissingIsolation("trust_domain"))
    );

    let mut grants = Grants::new();
    grants.insert(("alice", 1), BucketOp::ALL.into_iter().collect());
    let mut broker = broker_for(&grants);
    let no_tenant = BrokerRequest {
        tenant: None,
        principal: Some("alice".into()),
    };
    let no_principal = BrokerRequest {
        tenant: Some(1),
        principal: None,
    };
    let empty_principal = BrokerRequest {
        tenant: Some(1),
        principal: Some(String::new()),
    };
    for op in BucketOp::ALL {
        assert_eq!(
            run(&mut broker, &no_tenant, op, key(1)),
            Err(BrokerError::MissingIsolation("tenant"))
        );
        assert_eq!(
            run(&mut broker, &no_principal, op, key(1)),
            Err(BrokerError::MissingIsolation("principal"))
        );
        assert_eq!(
            run(&mut broker, &empty_principal, op, key(1)),
            Err(BrokerError::MissingIsolation("principal"))
        );
    }
    assert!(broker.storage().calls.is_empty());
}

#[test]
fn revoking_a_grant_takes_effect_on_the_next_request() {
    let mut grants = Grants::new();
    grants.insert(("alice", 1), BTreeSet::from([BucketOp::Get]));
    let mut broker = broker_for(&grants);
    let alice = BrokerRequest::new(1, "alice");
    assert_eq!(broker.get(&alice, &key(1)).unwrap(), vec![1; 4]);
    broker.revoke("alice", 1);
    assert_eq!(broker.get(&alice, &key(1)), Err(BrokerError::Unauthorized));
    assert_eq!(broker.storage().calls, vec![1]);
}
