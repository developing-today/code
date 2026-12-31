//! Integration tests for `id_store::bucket_locator` (Refs #10155, Refs #9136).
//!
//! Verifies tenant-scoped locator derivation, cross-tenant `ForeignLocator`
//! isolation, `Plaintext` vs `CiphertextOnly` fetch leakage boundaries,
//! removal accounting, and key-rotation epoch/re-encryption semantics.

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};

fn make_id(seed: u8) -> ContentId {
    let mut out = [0_u8; 32];
    for (idx, byte) in out.iter_mut().enumerate() {
        *byte = seed.wrapping_add((idx as u8).wrapping_mul(7));
    }
    out
}

fn make_key(seed: u8) -> BucketKey {
    let mut out = [0_u8; 32];
    for (idx, byte) in out.iter_mut().enumerate() {
        *byte = seed.wrapping_mul(13).wrapping_add(idx as u8);
    }
    BucketKey::from_bytes(out)
}

#[test]
fn empty_book_and_unregistered_tenant_errors() {
    let mut book = LocatorBook::new();
    let cid = make_id(1);

    assert_eq!(book.tenant_count(), 0);
    assert_eq!(book.total_objects(), 0);
    assert_eq!(book.total_ciphertext_bytes(), 0);
    assert_eq!(book.key_epoch(42), None);
    assert_eq!(book.object_count(42), Err(LocatorError::UnknownTenant(42)));
    assert_eq!(
        book.tenant_ciphertext_bytes(42),
        Err(LocatorError::UnknownTenant(42))
    );
    assert_eq!(
        book.contains_content(42, &cid),
        Err(LocatorError::UnknownTenant(42))
    );
    assert_eq!(
        book.put(42, cid, b"payload"),
        Err(LocatorError::UnknownTenant(42))
    );
    assert_eq!(
        book.locator_for(42, &cid),
        Err(LocatorError::UnknownTenant(42))
    );
    assert_eq!(book.remove(42, &cid), Err(LocatorError::UnknownTenant(42)));
    assert_eq!(
        book.rotate_key(42, make_key(9)),
        Err(LocatorError::UnknownTenant(42))
    );
    assert_eq!(
        book.fetch(42, 42, &cid),
        Err(LocatorError::UnknownTenant(42))
    );
}

#[test]
fn tenant_isolation_locators_and_ciphertext_only_fetches() {
    let mut book = LocatorBook::new();
    book.register_tenant(1, make_key(11));
    book.register_tenant(2, make_key(22));
    assert_eq!(book.tenant_count(), 2);
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.key_epoch(2), Some(0));

    let shared_cid = make_id(5);
    let plaintext = b"shared-bucket-confidential-record-payload";

    let loc_1 = match book.put(1, shared_cid, plaintext) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "put for tenant 1 failed: {err}");
            return;
        }
    };
    let loc_2 = match book.put(2, shared_cid, plaintext) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "put for tenant 2 failed: {err}");
            return;
        }
    };

    // Identical content under distinct tenant keys yields distinct opaque locators.
    assert_ne!(loc_1, loc_2);
    assert_ne!(loc_1.as_bytes(), loc_2.as_bytes());
    assert_eq!(book.locator_for(1, &shared_cid), Ok(loc_1));
    assert_eq!(book.resolve(1, &loc_1), Ok(shared_cid));
    assert_eq!(book.resolve(2, &loc_2), Ok(shared_cid));

    // Cross-tenant locator resolution must fail with ForeignLocator.
    assert_eq!(book.resolve(1, &loc_2), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(2, &loc_1), Err(LocatorError::ForeignLocator));

    // Owner receives plaintext; co-tenant receives ciphertext only.
    assert_eq!(
        book.fetch(1, 1, &shared_cid),
        Ok(Fetched::Plaintext(plaintext.to_vec()))
    );
    match book.fetch(2, 1, &shared_cid) {
        Ok(Fetched::CiphertextOnly(ct)) => {
            assert_eq!(ct.len(), plaintext.len());
            assert_ne!(ct.as_slice(), plaintext);
        }
        other => {
            assert!(
                false,
                "expected CiphertextOnly for co-tenant, got {other:?}"
            );
        }
    }

    // Unregistered requester or owner returns UnknownTenant.
    assert_eq!(
        book.fetch(99, 1, &shared_cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(1, 99, &shared_cid),
        Err(LocatorError::UnknownTenant(99))
    );
}

#[test]
fn remove_updates_accounting_and_invalidates_locator() {
    let mut book = LocatorBook::new();
    book.register_tenant(7, make_key(70));

    let cid_a = make_id(10);
    let cid_b = make_id(20);
    let payload_a = b"alpha-chunk";
    let payload_b = b"beta-chunk-extended";

    let loc_a = match book.put(7, cid_a, payload_a) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "put cid_a failed: {err}");
            return;
        }
    };
    let loc_b = match book.put(7, cid_b, payload_b) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "put cid_b failed: {err}");
            return;
        }
    };

    assert_eq!(book.object_count(7), Ok(2));
    assert_eq!(book.total_objects(), 2);
    assert_eq!(
        book.tenant_ciphertext_bytes(7),
        Ok(payload_a.len() + payload_b.len())
    );
    assert_eq!(
        book.total_ciphertext_bytes(),
        payload_a.len() + payload_b.len()
    );
    assert_eq!(book.contains_content(7, &cid_a), Ok(true));

    // Removing cid_a succeeds once, returns false on repeat, and invalidates its locator.
    assert_eq!(book.remove(7, &cid_a), Ok(true));
    assert_eq!(book.remove(7, &cid_a), Ok(false));
    assert_eq!(book.contains_content(7, &cid_a), Ok(false));
    assert_eq!(book.object_count(7), Ok(1));
    assert_eq!(book.tenant_ciphertext_bytes(7), Ok(payload_b.len()));
    assert_eq!(book.resolve(7, &loc_a), Err(LocatorError::ForeignLocator));
    assert_eq!(
        book.locator_for(7, &cid_a),
        Err(LocatorError::UnknownContent(cid_a))
    );
    assert_eq!(book.resolve(7, &loc_b), Ok(cid_b));
}

#[test]
fn rotate_key_rekeys_ciphertext_and_rotates_locators_preserving_content_ids() {
    let mut book = LocatorBook::new();
    book.register_tenant(10, make_key(1));
    book.register_tenant(20, make_key(2));

    let cid = make_id(33);
    // Use > 32 bytes to span multiple 32-byte keystream blocks during in-place rekeying.
    let plaintext = b"multi-block-payload-exceeding-thirty-two-bytes-for-in-place-rekey-check";

    let old_loc = match book.put(10, cid, plaintext) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "put failed: {err}");
            return;
        }
    };
    let old_ct = match book.fetch(20, 10, &cid) {
        Ok(Fetched::CiphertextOnly(ct)) => ct,
        other => {
            assert!(false, "expected initial ciphertext, got {other:?}");
            return;
        }
    };

    let new_epoch = match book.rotate_key(10, make_key(99)) {
        Ok(ep) => ep,
        Err(err) => {
            assert!(false, "rotate_key failed: {err}");
            return;
        }
    };
    assert_eq!(new_epoch, 1);
    assert_eq!(book.key_epoch(10), Some(1));

    // Old locator stops resolving; new locator resolves to the unchanged canonical ContentId.
    assert_eq!(
        book.resolve(10, &old_loc),
        Err(LocatorError::ForeignLocator)
    );
    let new_loc = match book.locator_for(10, &cid) {
        Ok(loc) => loc,
        Err(err) => {
            assert!(false, "locator_for after rotation failed: {err}");
            return;
        }
    };
    assert_ne!(new_loc, old_loc);
    assert_eq!(book.resolve(10, &new_loc), Ok(cid));

    // Owner still recovers exact plaintext; co-tenant sees re-encrypted ciphertext of same length.
    assert_eq!(
        book.fetch(10, 10, &cid),
        Ok(Fetched::Plaintext(plaintext.to_vec()))
    );
    match book.fetch(20, 10, &cid) {
        Ok(Fetched::CiphertextOnly(new_ct)) => {
            assert_eq!(new_ct.len(), plaintext.len());
            assert_ne!(new_ct, old_ct);
            assert_ne!(new_ct.as_slice(), plaintext);
        }
        other => {
            assert!(false, "expected rekeyed ciphertext, got {other:?}");
        }
    }
}

#[test]
fn register_tenant_replaces_existing_namespace_and_resets_epoch() {
    let mut book = LocatorBook::new();
    book.register_tenant(5, make_key(5));
    let cid = make_id(8);
    assert!(book.put(5, cid, b"ephemeral").is_ok());
    assert_eq!(book.rotate_key(5, make_key(6)), Ok(1));
    assert_eq!(book.object_count(5), Ok(1));

    book.register_tenant(5, make_key(7));
    assert_eq!(book.key_epoch(5), Some(0));
    assert_eq!(book.object_count(5), Ok(0));
    assert_eq!(book.tenant_ciphertext_bytes(5), Ok(0));
    assert_eq!(book.contains_content(5, &cid), Ok(false));
}

#[test]
fn locator_error_display_messages_are_non_empty_and_descriptive() {
    let unknown_tenant = LocatorError::UnknownTenant(123).to_string();
    assert!(unknown_tenant.contains("123"));

    let unknown_content = LocatorError::UnknownContent([0xab_u8; 32]).to_string();
    assert!(unknown_content.contains("abababab"));

    let foreign = LocatorError::ForeignLocator.to_string();
    assert!(foreign.contains("namespace"));
}
