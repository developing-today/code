//! Integration tests for `id_store::bucket_locator` covering multi-tenant
//! locator isolation, co-tenant ciphertext-only fetch bounds, key-epoch
//! rotation, and storage byte accounting.
//!
//! Refs #10155, Refs #9136.

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};

fn content_id(tag: u8) -> ContentId {
    [tag; 32]
}

fn bucket_key(seed: u8) -> BucketKey {
    BucketKey::from_bytes([seed; 32])
}

#[test]
fn same_content_id_yields_distinct_locators_and_blocks_foreign_resolution()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0x11));
    book.register_tenant(2, bucket_key(0x22));

    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(2), Some(0));
    assert_eq!(book.key_epoch(99), None);

    let cid = content_id(0xAA);
    let payload = b"shared-plaintext-document";

    let loc_t1 = book.put(1, cid, payload)?;
    let loc_t2 = book.put(2, cid, payload)?;

    // Identical plaintext + content ID under different tenant keys produce unrelated locators.
    assert_ne!(loc_t1.as_bytes(), loc_t2.as_bytes());
    assert_eq!(book.locator_for(1, &cid)?, loc_t1);
    assert_eq!(book.locator_for(2, &cid)?, loc_t2);

    // Resolution succeeds inside the owning tenant's namespace and fails closed across tenants.
    assert_eq!(book.resolve(1, &loc_t1)?, cid);
    assert_eq!(book.resolve(2, &loc_t2)?, cid);
    assert_eq!(book.resolve(1, &loc_t2), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(2, &loc_t1), Err(LocatorError::ForeignLocator));
    assert_eq!(
        book.resolve(99, &loc_t1),
        Err(LocatorError::UnknownTenant(99))
    );

    Ok(())
}

#[test]
fn owner_fetch_decrypts_plaintext_while_cotenant_receives_ciphertext_only()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(10, bucket_key(0x33));
    book.register_tenant(20, bucket_key(0x44));

    let cid = content_id(0x55);
    let plaintext = b"confidential-tenant-record-payload";
    book.put(10, cid, plaintext)?;

    // Owner receives exact plaintext.
    let owner_view = book.fetch(10, 10, &cid)?;
    assert_eq!(owner_view, Fetched::Plaintext(plaintext.to_vec()));

    // Co-tenant receives ciphertext only, never equal to plaintext.
    let cotenant_view = book.fetch(20, 10, &cid)?;
    match cotenant_view {
        Fetched::CiphertextOnly(ct) => {
            assert_eq!(ct.len(), plaintext.len());
            assert_ne!(ct.as_slice(), plaintext);
        }
        Fetched::Plaintext(_) => {
            assert!(false, "co-tenant must never receive plaintext");
        }
    }

    // Missing content or unknown tenant fails with explicit error.
    let missing = content_id(0xEE);
    assert_eq!(
        book.fetch(10, 10, &missing),
        Err(LocatorError::UnknownContent(missing))
    );
    assert_eq!(
        book.fetch(999, 10, &cid),
        Err(LocatorError::UnknownTenant(999))
    );

    Ok(())
}

#[test]
fn key_rotation_advances_epoch_invalidates_old_locator_and_preserves_plaintext()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(7, bucket_key(0x01));

    let cid = content_id(0x77);
    let plaintext = b"rotation-invariant-content";
    let old_loc = book.put(7, cid, plaintext)?;

    let new_epoch = book.rotate_key(7, bucket_key(0x02))?;
    assert_eq!(new_epoch, 1);
    assert_eq!(book.key_epoch(7), Some(1));

    let new_loc = book.locator_for(7, &cid)?;
    assert_ne!(old_loc, new_loc);

    // Old locator stops resolving; new locator resolves to the unchanged canonical content ID.
    assert_eq!(book.resolve(7, &old_loc), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(7, &new_loc)?, cid);

    // Owner still recovers the exact plaintext after in-place rekeying.
    assert_eq!(
        book.fetch(7, 7, &cid)?,
        Fetched::Plaintext(plaintext.to_vec())
    );

    Ok(())
}

#[test]
fn object_counts_ciphertext_bytes_and_removal_accounting_stay_consistent()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0xA1));
    book.register_tenant(2, bucket_key(0xB2));

    let c1 = content_id(0x01);
    let c2 = content_id(0x02);
    let loc_c1 = book.put(1, c1, b"12345")?;
    book.put(2, c2, b"1234567890")?;

    assert!(book.contains_content(1, &c1)?);
    assert!(!book.contains_content(1, &c2)?);
    assert_eq!(book.object_count(1)?, 1);
    assert_eq!(book.object_count(2)?, 1);
    assert_eq!(book.total_objects(), 2);
    assert_eq!(book.tenant_ciphertext_bytes(1)?, 5);
    assert_eq!(book.tenant_ciphertext_bytes(2)?, 10);
    assert_eq!(book.total_ciphertext_bytes(), 15);

    // Removing c1 clears both object and reverse locator index and updates totals.
    assert!(book.remove(1, &c1)?);
    assert!(!book.remove(1, &c1)?);
    assert!(!book.contains_content(1, &c1)?);
    assert_eq!(book.resolve(1, &loc_c1), Err(LocatorError::ForeignLocator));
    assert_eq!(book.object_count(1)?, 0);
    assert_eq!(book.total_objects(), 1);
    assert_eq!(book.tenant_ciphertext_bytes(1)?, 0);
    assert_eq!(book.total_ciphertext_bytes(), 10);

    Ok(())
}
