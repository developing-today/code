//! Integration contract tests for `id_store::bucket_broker` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::bucket_broker::{
    BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey, TrustMode,
};

#[test]
fn bucket_op_strings_and_object_key_roundtrip() {
    assert_eq!(BucketOp::ALL.len(), 5);
    let names: Vec<&str> = BucketOp::ALL.iter().map(|op| op.as_str()).collect();
    assert!(names.contains(&"get"));
    assert!(names.contains(&"list"));
    assert!(names.contains(&"head"));
    assert!(names.contains(&"put"));
    assert!(names.contains(&"delete"));

    let raw = [0xABu8; 32];
    let key = ObjectKey::from_bytes(raw);
    assert_eq!(key.as_bytes(), &raw);
}

#[test]
fn grant_crud_revoke_and_cross_tenant_denial() {
    let bucket = BucketRef {
        bucket_id: String::from("shared-b78"),
        trust_domain: String::from("domain-main"),
        mode: TrustMode::BrokeredUntrusted,
    };
    let mut broker = BucketBroker::new(bucket.clone(), MemoryStorage::new()).unwrap();
    assert_eq!(broker.bucket(), &bucket);

    broker.register_tenant(1, "domain-main");
    broker.register_tenant(2, "domain-main");
    broker.register_tenant(3, "domain-foreign");

    broker.grant(
        "alice",
        1,
        [
            BucketOp::Put,
            BucketOp::Get,
            BucketOp::Head,
            BucketOp::List,
            BucketOp::Delete,
        ],
    );

    let req_t1 = BrokerRequest::new(1, "alice");
    let req_t2 = BrokerRequest::new(2, "alice");
    let req_t3 = BrokerRequest::new(3, "alice");
    let key = ObjectKey::from_bytes([1u8; 32]);

    broker.put(&req_t1, key, b"hello-b78".to_vec()).unwrap();
    assert_eq!(broker.get(&req_t1, &key).unwrap(), b"hello-b78");
    assert_eq!(broker.head(&req_t1, &key).unwrap(), 9);
    assert_eq!(broker.list(&req_t1).unwrap(), vec![key]);

    // Cross-tenant and foreign-domain requests must be denied.
    assert!(broker.get(&req_t2, &key).is_err());
    assert!(broker.get(&req_t3, &key).is_err());

    // Delete works while granted, then revoke denies subsequent calls.
    broker.delete(&req_t1, &key).unwrap();
    broker.revoke("alice", 1);
    assert!(broker.list(&req_t1).is_err());
}
