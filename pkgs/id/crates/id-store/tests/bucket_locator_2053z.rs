//! Integration tests for `id_store::bucket_locator` (#10155): multi-tenant
//! encrypted object locator isolation, co-tenant ciphertext-only fetch,
//! in-place key rotation across multi-block payloads, and quota metering.

use anyhow::Result;
use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};

#[test]
fn tenant_isolation_blocks_foreign_locators_and_returns_ciphertext_to_cotenants() -> Result<()> {
    let mut book = LocatorBook::new();
    book.register_tenant(10, BucketKey::from_bytes([0x10; 32]));
    book.register_tenant(20, BucketKey::from_bytes([0x20; 32]));

    let content: ContentId = [0xab; 32];
    let plaintext = b"shared-bucket confidential payload spanning >32 bytes for keystream blocks";

    let loc_10 = book.put(10, content, plaintext)?;
    let loc_20 = book.put(20, content, plaintext)?;

    // Identical canonical content ID produces distinct tenant-opaque locators.
    assert_ne!(loc_10, loc_20);
    assert_ne!(loc_10.as_bytes(), &content);
    assert_eq!(book.locator_for(10, &content)?, loc_10);
    assert_eq!(book.resolve(10, &loc_10)?, content);

    // Cross-tenant locator resolution fails closed with ForeignLocator.
    assert_eq!(book.resolve(20, &loc_10), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(10, &loc_20), Err(LocatorError::ForeignLocator));

    // Owner receives decrypted plaintext; co-tenant receives ciphertext only.
    assert_eq!(
        book.fetch(10, 10, &content)?,
        Fetched::Plaintext(plaintext.to_vec())
    );
    let cotenant_view = book.fetch(20, 10, &content)?;
    match cotenant_view {
        Fetched::CiphertextOnly(bytes) => {
            assert_eq!(bytes.len(), plaintext.len());
            assert_ne!(bytes.as_slice(), plaintext);
        }
        Fetched::Plaintext(_) => {
            anyhow::bail!("co-tenant must never receive owner plaintext");
        }
    }

    // Unregistered tenants and missing content return typed errors.
    assert_eq!(
        book.fetch(99, 10, &content),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(10, 99, &content),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(10, 10, &[0xff; 32]),
        Err(LocatorError::UnknownContent([0xff; 32]))
    );
    assert_eq!(
        book.locator_for(10, &[0xff; 32]),
        Err(LocatorError::UnknownContent([0xff; 32]))
    );
    Ok(())
}

#[test]
fn key_rotation_advances_epoch_rekeys_multiblock_payloads_and_invalidates_old_locators()
-> Result<()> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, BucketKey::from_bytes([0x01; 32]));
    book.register_tenant(2, BucketKey::from_bytes([0x02; 32]));

    let cid_empty: ContentId = [0x00; 32];
    let cid_multi: ContentId = [0x33; 32];
    let payload_multi: Vec<u8> = (0_u8..113_u8).collect();

    let loc_empty_e0 = book.put(1, cid_empty, b"")?;
    let loc_multi_e0 = book.put(1, cid_multi, &payload_multi)?;
    let loc_other_e0 = book.put(2, cid_multi, b"tenant-2-untouched")?;

    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(999), None);

    let e1 = book.rotate_key(1, BucketKey::from_bytes([0xa1; 32]))?;
    assert_eq!(e1, 1);
    assert_eq!(book.key_epoch(1), Some(1));
    assert_eq!(book.key_epoch(2), Some(0));

    // Epoch-0 locators are invalidated for tenant 1; tenant 2 is unaffected.
    assert_eq!(
        book.resolve(1, &loc_empty_e0),
        Err(LocatorError::ForeignLocator)
    );
    assert_eq!(
        book.resolve(1, &loc_multi_e0),
        Err(LocatorError::ForeignLocator)
    );
    assert_eq!(book.resolve(2, &loc_other_e0)?, cid_multi);

    // Canonical content IDs stay unchanged and owner plaintext survives multiple rotations.
    let loc_multi_e1 = book.locator_for(1, &cid_multi)?;
    assert_ne!(loc_multi_e1, loc_multi_e0);
    assert_eq!(book.resolve(1, &loc_multi_e1)?, cid_multi);
    assert_eq!(
        book.fetch(1, 1, &cid_empty)?,
        Fetched::Plaintext(Vec::new())
    );
    assert_eq!(
        book.fetch(1, 1, &cid_multi)?,
        Fetched::Plaintext(payload_multi.clone())
    );

    let e2 = book.rotate_key(1, BucketKey::from_bytes([0xb2; 32]))?;
    assert_eq!(e2, 2);
    assert_eq!(
        book.resolve(1, &loc_multi_e1),
        Err(LocatorError::ForeignLocator)
    );
    assert_eq!(
        book.fetch(1, 1, &cid_multi)?,
        Fetched::Plaintext(payload_multi)
    );
    assert_eq!(
        book.rotate_key(999, BucketKey::from_bytes([0xff; 32])),
        Err(LocatorError::UnknownTenant(999))
    );
    Ok(())
}

#[test]
fn quota_metering_remove_and_reregister_keep_counts_and_reverse_index_consistent() -> Result<()> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, BucketKey::from_bytes([0x11; 32]));
    book.register_tenant(2, BucketKey::from_bytes([0x22; 32]));

    let cid_a: ContentId = [0xaa; 32];
    let cid_b: ContentId = [0xbb; 32];

    let loc_a = book.put(1, cid_a, b"123456")?;
    let _loc_b = book.put(2, cid_b, b"123456789")?;
    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.object_count(1)?, 1);
    assert_eq!(book.object_count(2)?, 1);
    assert_eq!(book.total_objects(), 2);
    assert_eq!(book.tenant_ciphertext_bytes(1)?, 6);
    assert_eq!(book.tenant_ciphertext_bytes(2)?, 9);
    assert_eq!(book.total_ciphertext_bytes(), 15);
    assert!(book.contains_content(1, &cid_a)?);
    assert!(!book.contains_content(1, &cid_b)?);

    // Overwriting same content ID updates metered bytes without inflating object count.
    let _ = book.put(1, cid_a, b"ab")?;
    assert_eq!(book.object_count(1)?, 1);
    assert_eq!(book.tenant_ciphertext_bytes(1)?, 2);
    assert_eq!(book.total_ciphertext_bytes(), 11);

    // Removing evicts both ciphertext and reverse locator entry.
    assert!(book.remove(1, &cid_a)?);
    assert!(!book.remove(1, &cid_a)?);
    assert!(!book.contains_content(1, &cid_a)?);
    assert_eq!(book.resolve(1, &loc_a), Err(LocatorError::ForeignLocator));
    assert_eq!(book.total_objects(), 1);
    assert_eq!(book.total_ciphertext_bytes(), 9);

    // Re-registering tenant 2 resets its namespace to a fresh empty bucket at epoch 0.
    let _ = book.rotate_key(2, BucketKey::from_bytes([0x23; 32]))?;
    assert_eq!(book.key_epoch(2), Some(1));
    book.register_tenant(2, BucketKey::from_bytes([0x24; 32]));
    assert_eq!(book.key_epoch(2), Some(0));
    assert_eq!(book.object_count(2)?, 0);
    assert_eq!(book.total_ciphertext_bytes(), 0);
    Ok(())
}
