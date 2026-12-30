//! Integration contract tests for `id_store::recommendation_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RECORD_SCHEMA, RecordBackend, StoreError,
};

#[test]
fn memory_backend_crud_capacity_and_unavailability() {
    assert_eq!(RECORD_SCHEMA, "id/recommendation-store-record/v1");

    let mut backend = MemoryBackend::with_max_records(2);
    assert!(backend.is_empty());
    assert_eq!(backend.len(), 0);

    let g1 = backend.put("k1", None, b"v1".to_vec()).unwrap();
    assert_eq!(backend.len(), 1);
    let loaded = backend.get("k1").unwrap().unwrap();
    assert_eq!(loaded.generation, g1);
    assert_eq!(loaded.bytes, b"v1");

    // Stale generation CAS must fail.
    assert!(matches!(
        backend.put("k1", Some(g1 + 99), b"v2".to_vec()),
        Err(StoreError::Stale)
    ));

    // Correct generation succeeds.
    let g2 = backend.put("k1", Some(g1), b"v2".to_vec()).unwrap();
    assert!(g2 > g1);

    backend.put("k2", None, b"v2".to_vec()).unwrap();
    // Third distinct key exceeds max_records = 2.
    assert!(backend.put("k3", None, b"v3".to_vec()).is_err());

    // Unavailable backend refuses reads and writes.
    backend.set_unavailable(true);
    assert!(matches!(backend.get("k1"), Err(StoreError::Unavailable)));
    backend.set_unavailable(false);
    assert_eq!(backend.keys().len(), 2);

    let key = IdempotencyKey(String::from("idem-1"));
    assert_eq!(key.0, "idem-1");
    let principal = Principal {
        tenant: String::from("t1"),
        id: String::from("u1"),
        admin: false,
    };
    assert!(!principal.admin);
}
