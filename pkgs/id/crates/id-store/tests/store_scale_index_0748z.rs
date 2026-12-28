//! Cloud multi-tenant storage scaling and key-rotation integration tests for
//! `id_store::bucket_locator` covering tenant isolation, ciphertext metering,
//! reverse locator resolution, epoch rotation, and removal eviction.
//!
//! Refs #4405.

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};

#[test]
fn tenant_isolation_metering_and_co_tenant_ciphertext_boundary() -> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    let key_a = BucketKey::from_bytes([0x11; 32]);
    let key_b = BucketKey::from_bytes([0x22; 32]);
    book.register_tenant(1, key_a);
    book.register_tenant(2, key_b);

    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(99), None);

    let cid = [0xAB; 32];
    let payload = b"cloud-scale-tenant-payload";
    let loc_a = book.put(1, cid, payload)?;

    assert!(book.contains_content(1, &cid)?);
    assert!(!book.contains_content(2, &cid)?);
    assert_eq!(book.object_count(1)?, 1);
    assert_eq!(book.total_objects(), 1);
    assert_eq!(book.tenant_ciphertext_bytes(1)?, payload.len());
    assert_eq!(book.total_ciphertext_bytes(), payload.len());
    assert_eq!(book.locator_for(1, &cid)?, loc_a);
    assert_eq!(book.resolve(1, &loc_a)?, cid);
    assert_eq!(book.resolve(2, &loc_a), Err(LocatorError::ForeignLocator));

    let owner_read = book.fetch(1, 1, &cid)?;
    assert_eq!(owner_read, Fetched::Plaintext(payload.to_vec()));

    let cotenant_read = book.fetch(2, 1, &cid)?;
    assert!(matches!(
        cotenant_read,
        Fetched::CiphertextOnly(ref bytes) if bytes.len() == payload.len() && bytes.as_slice() != payload
    ));

    assert_eq!(
        book.fetch(99, 1, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(1, 1, &[0xCD; 32]),
        Err(LocatorError::UnknownContent([0xCD; 32]))
    );
    Ok(())
}

#[test]
fn key_rotation_rekeys_locators_preserves_plaintext_and_remove_evicts_reverse_index()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(7, BucketKey::from_bytes([0x33; 32]));

    let cid = [0x44; 32];
    let payload = b"rotate-and-evict-data";
    let loc_v0 = book.put(7, cid, payload)?;

    let new_epoch = book.rotate_key(7, BucketKey::from_bytes([0x55; 32]))?;
    assert_eq!(new_epoch, 1);
    assert_eq!(book.key_epoch(7), Some(1));

    let loc_v1 = book.locator_for(7, &cid)?;
    assert_ne!(loc_v0.as_bytes(), loc_v1.as_bytes());
    assert_eq!(book.resolve(7, &loc_v0), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(7, &loc_v1)?, cid);
    assert_eq!(
        book.fetch(7, 7, &cid)?,
        Fetched::Plaintext(payload.to_vec())
    );

    assert!(book.remove(7, &cid)?);
    assert!(!book.remove(7, &cid)?);
    assert_eq!(book.object_count(7)?, 0);
    assert_eq!(book.tenant_ciphertext_bytes(7)?, 0);
    assert_eq!(book.resolve(7, &loc_v1), Err(LocatorError::ForeignLocator));
    Ok(())
}
