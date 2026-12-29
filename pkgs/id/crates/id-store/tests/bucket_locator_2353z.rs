//! Regression tests for `id_store::bucket_locator::LocatorBook` covering
//! tenant-scoped locator isolation, ciphertext-only co-tenant fetches,
//! in-place key rotation across epochs, object removal, and quota metering
//! (Refs #10155).

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};

fn content_id(seed: u8) -> ContentId {
    let mut id = [0u8; 32];
    for (idx, slot) in id.iter_mut().enumerate() {
        *slot = seed.wrapping_add(u8::try_from(idx).unwrap_or(0));
    }
    id
}

#[test]
fn tenant_isolation_and_ciphertext_only_co_tenant_fetch() -> Result<(), Box<dyn std::error::Error>>
{
    let mut book = LocatorBook::new();
    book.register_tenant(1, BucketKey::from_bytes([0x11; 32]));
    book.register_tenant(2, BucketKey::from_bytes([0x22; 32]));
    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(99), None);

    let cid = content_id(7);
    let plaintext = b"shared-bucket-confidential-payload";
    let loc_t1 = book.put(1, cid, plaintext)?;
    let loc_t2 = book.put(2, cid, plaintext)?;

    // Identical plaintext + content ID yields unrelated locators across tenants.
    assert_ne!(loc_t1.as_bytes(), loc_t2.as_bytes());
    assert_eq!(book.resolve(1, &loc_t1)?, cid);
    assert_eq!(book.resolve(2, &loc_t2)?, cid);
    assert_eq!(book.resolve(1, &loc_t2), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(2, &loc_t1), Err(LocatorError::ForeignLocator));

    // Owner receives plaintext; co-tenant receives ciphertext only (distinct from plaintext).
    assert_eq!(
        book.fetch(1, 1, &cid)?,
        Fetched::Plaintext(plaintext.to_vec())
    );
    let co_tenant = book.fetch(2, 1, &cid)?;
    match co_tenant {
        Fetched::CiphertextOnly(bytes) => {
            assert_eq!(bytes.len(), plaintext.len());
            assert_ne!(bytes.as_slice(), plaintext);
        }
        Fetched::Plaintext(_) => {
            return Err("co-tenant fetch must never return plaintext".into());
        }
    }

    // Unregistered requester or owner returns UnknownTenant.
    assert_eq!(
        book.fetch(99, 1, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(1, 99, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    Ok(())
}

#[test]
fn key_rotation_moves_locators_preserves_content_id_and_decrypts_multi_block()
-> Result<(), Box<dyn std::error::Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(7, BucketKey::from_bytes([0x33; 32]));

    // Multi-block payload (> 32 bytes) exercises chunked in-place rekeying.
    let payload: Vec<u8> = (0u8..100).collect();
    let cid = content_id(42);
    let loc_e0 = book.put(7, cid, &payload)?;
    assert_eq!(book.locator_for(7, &cid)?, loc_e0);

    let new_epoch = book.rotate_key(7, BucketKey::from_bytes([0x44; 32]))?;
    assert_eq!(new_epoch, 1);
    assert_eq!(book.key_epoch(7), Some(1));

    let loc_e1 = book.locator_for(7, &cid)?;
    assert_ne!(loc_e0, loc_e1);
    assert_eq!(book.resolve(7, &loc_e0), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(7, &loc_e1)?, cid);
    assert_eq!(book.fetch(7, 7, &cid)?, Fetched::Plaintext(payload));

    assert_eq!(
        book.rotate_key(404, BucketKey::from_bytes([0x55; 32])),
        Err(LocatorError::UnknownTenant(404))
    );
    Ok(())
}

#[test]
fn quota_metering_and_remove_clean_up_reverse_locators() -> Result<(), Box<dyn std::error::Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(10, BucketKey::from_bytes([0xaa; 32]));
    book.register_tenant(20, BucketKey::from_bytes([0xbb; 32]));

    let c1 = content_id(1);
    let c2 = content_id(2);
    let loc1 = book.put(10, c1, b"123456")?;
    let _loc2 = book.put(20, c2, b"1234567890")?;

    assert_eq!(book.object_count(10)?, 1);
    assert_eq!(book.object_count(20)?, 1);
    assert_eq!(book.total_objects(), 2);
    assert_eq!(book.tenant_ciphertext_bytes(10)?, 6);
    assert_eq!(book.tenant_ciphertext_bytes(20)?, 10);
    assert_eq!(book.total_ciphertext_bytes(), 16);
    assert!(book.contains_content(10, &c1)?);
    assert!(!book.contains_content(10, &c2)?);

    assert!(book.remove(10, &c1)?);
    assert!(!book.remove(10, &c1)?);
    assert!(!book.contains_content(10, &c1)?);
    assert_eq!(book.object_count(10)?, 0);
    assert_eq!(book.tenant_ciphertext_bytes(10)?, 0);
    assert_eq!(book.total_ciphertext_bytes(), 10);
    assert_eq!(book.resolve(10, &loc1), Err(LocatorError::ForeignLocator));
    assert_eq!(
        book.locator_for(10, &c1),
        Err(LocatorError::UnknownContent(c1))
    );
    assert_eq!(
        book.object_count(999),
        Err(LocatorError::UnknownTenant(999))
    );
    Ok(())
}
