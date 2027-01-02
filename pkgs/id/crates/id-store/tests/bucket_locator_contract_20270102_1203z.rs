//! Contract tests for `id_store::bucket_locator` shared-bucket isolation and rotation (Refs #10155).

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};

#[test]
fn same_content_across_tenants_gets_unrelated_locators_and_co_tenant_sees_ciphertext_only()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(10, BucketKey::from_bytes([0x10_u8; 32]));
    book.register_tenant(20, BucketKey::from_bytes([0x20_u8; 32]));

    let content_id = [0x42_u8; 32];
    let plaintext = b"shared-bucket plaintext spanning two 32-byte keystream blocks cleanly!";

    let loc_10 = book.put(10, content_id, plaintext)?;
    let loc_20 = book.put(20, content_id, plaintext)?;
    assert_ne!(loc_10, loc_20);
    assert_ne!(loc_10.as_bytes(), &content_id);
    assert_ne!(loc_20.as_bytes(), &content_id);

    // Resolution is strictly tenant-scoped.
    assert_eq!(book.resolve(10, &loc_10)?, content_id);
    assert_eq!(book.resolve(20, &loc_20)?, content_id);
    assert_eq!(book.resolve(10, &loc_20), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(20, &loc_10), Err(LocatorError::ForeignLocator));

    // Owner gets plaintext; co-tenant gets ciphertext only and never plaintext.
    assert_eq!(
        book.fetch(10, 10, &content_id)?,
        Fetched::Plaintext(plaintext.to_vec())
    );
    match book.fetch(20, 10, &content_id)? {
        Fetched::CiphertextOnly(ct) => {
            assert_eq!(ct.len(), plaintext.len());
            assert_ne!(ct.as_slice(), plaintext);
        }
        Fetched::Plaintext(_) => {
            assert!(false, "co-tenant must never receive owner plaintext");
        }
    }
    Ok(())
}

#[test]
fn multi_rotation_advances_epoch_invalidates_prior_locators_and_preserves_plaintext()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, BucketKey::from_bytes([0x01_u8; 32]));
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(999), None);

    let cid = [0x99_u8; 32];
    let payload = vec![0x5A_u8; 100];
    let loc_e0 = book.put(1, cid, &payload)?;

    let e1 = book.rotate_key(1, BucketKey::from_bytes([0x02_u8; 32]))?;
    assert_eq!(e1, 1);
    let loc_e1 = book.locator_for(1, &cid)?;
    assert_ne!(loc_e0, loc_e1);
    assert_eq!(book.resolve(1, &loc_e0), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(1, &loc_e1)?, cid);
    assert_eq!(book.fetch(1, 1, &cid)?, Fetched::Plaintext(payload.clone()));

    let e2 = book.rotate_key(1, BucketKey::from_bytes([0x03_u8; 32]))?;
    assert_eq!(e2, 2);
    let loc_e2 = book.locator_for(1, &cid)?;
    assert_ne!(loc_e1, loc_e2);
    assert_ne!(loc_e0, loc_e2);
    assert_eq!(book.resolve(1, &loc_e1), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(1, &loc_e2)?, cid);
    assert_eq!(book.fetch(1, 1, &cid)?, Fetched::Plaintext(payload));
    Ok(())
}

#[test]
fn unknown_tenant_and_unknown_content_errors_and_quota_metering_stay_consistent()
-> Result<(), LocatorError> {
    let mut book = LocatorBook::new();
    let cid_a = [0xAA_u8; 32];
    let cid_b = [0xBB_u8; 32];

    assert_eq!(book.put(5, cid_a, b"x"), Err(LocatorError::UnknownTenant(5)));
    assert_eq!(
        book.locator_for(5, &cid_a),
        Err(LocatorError::UnknownTenant(5))
    );
    assert_eq!(
        book.contains_content(5, &cid_a),
        Err(LocatorError::UnknownTenant(5))
    );
    assert_eq!(
        book.remove(5, &cid_a),
        Err(LocatorError::UnknownTenant(5))
    );
    assert_eq!(
        book.rotate_key(5, BucketKey::from_bytes([0; 32])),
        Err(LocatorError::UnknownTenant(5))
    );

    book.register_tenant(5, BucketKey::from_bytes([0x05_u8; 32]));
    book.register_tenant(6, BucketKey::from_bytes([0x06_u8; 32]));
    assert_eq!(
        book.locator_for(5, &cid_a),
        Err(LocatorError::UnknownContent(cid_a))
    );
    assert_eq!(
        book.fetch(5, 5, &cid_a),
        Err(LocatorError::UnknownContent(cid_a))
    );
    assert_eq!(
        book.fetch(99, 5, &cid_a),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(5, 99, &cid_a),
        Err(LocatorError::UnknownTenant(99))
    );

    let loc_a = book.put(5, cid_a, b"123456")?;
    let _loc_b = book.put(6, cid_b, b"1234567890")?;
    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.object_count(5)?, 1);
    assert_eq!(book.object_count(6)?, 1);
    assert_eq!(book.total_objects(), 2);
    assert_eq!(book.tenant_ciphertext_bytes(5)?, 6);
    assert_eq!(book.tenant_ciphertext_bytes(6)?, 10);
    assert_eq!(book.total_ciphertext_bytes(), 16);

    assert!(book.remove(5, &cid_a)?);
    assert!(!book.contains_content(5, &cid_a)?);
    assert_eq!(book.resolve(5, &loc_a), Err(LocatorError::ForeignLocator));
    assert_eq!(book.total_objects(), 1);
    assert_eq!(book.total_ciphertext_bytes(), 10);
    Ok(())
}
