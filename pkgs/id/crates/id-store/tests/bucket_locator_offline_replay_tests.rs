//! Offline-replay verification tests for `id_store::bucket_locator` (#10155).
//!
//! Covers cross-tenant locator opacity and `ForeignLocator` isolation,
//! ciphertext-only co-tenant fetches across multi-block payloads, stale-epoch
//! locator invalidation (including same-key and multi-epoch rotations),
//! reverse-index cleanup and idempotency on `remove`, namespace reset on
//! `register_tenant`, and deterministic offline replay equivalence with
//! quota metering.

use std::error::Error;

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};

fn content_id(seed: u8) -> ContentId {
    [seed; 32]
}

fn bucket_key(seed: u8) -> BucketKey {
    BucketKey::from_bytes([seed; 32])
}

#[test]
fn offline_replay_cross_tenant_locator_opacity_and_foreign_refusal() -> Result<(), Box<dyn Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0x11));
    book.register_tenant(2, bucket_key(0x22));

    let cid = content_id(0xab);
    let plaintext = b"shared canonical content across two isolated tenants";

    let loc_t1 = book.put(1, cid, plaintext)?;
    let loc_t2 = book.put(2, cid, plaintext)?;

    assert_ne!(loc_t1, loc_t2);
    assert_ne!(loc_t1.as_bytes(), &cid);
    assert_ne!(loc_t2.as_bytes(), &cid);

    assert_eq!(book.resolve(1, &loc_t1), Ok(cid));
    assert_eq!(book.resolve(2, &loc_t2), Ok(cid));
    assert_eq!(book.resolve(1, &loc_t2), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(2, &loc_t1), Err(LocatorError::ForeignLocator));

    // Unregistered tenant fails closed across all broker operations.
    assert_eq!(book.key_epoch(99), None);
    assert_eq!(
        book.resolve(99, &loc_t1),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.put(99, cid, plaintext),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.locator_for(99, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(book.remove(99, &cid), Err(LocatorError::UnknownTenant(99)));
    assert_eq!(
        book.rotate_key(99, bucket_key(0x99)),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.contains_content(99, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(book.object_count(99), Err(LocatorError::UnknownTenant(99)));
    assert_eq!(
        book.tenant_ciphertext_bytes(99),
        Err(LocatorError::UnknownTenant(99))
    );

    Ok(())
}

#[test]
fn offline_replay_co_tenant_fetch_is_ciphertext_only_and_never_matches_plaintext()
-> Result<(), Box<dyn Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0x31));
    book.register_tenant(2, bucket_key(0x32));

    let cid = content_id(0xcd);
    let plaintext: Vec<u8> = (0_u8..97_u8).collect();
    let _loc = book.put(1, cid, &plaintext)?;

    assert_eq!(
        book.fetch(1, 1, &cid)?,
        Fetched::Plaintext(plaintext.clone())
    );

    let Fetched::CiphertextOnly(ciphertext) = book.fetch(2, 1, &cid)? else {
        return Err("expected CiphertextOnly for co-tenant fetch".into());
    };
    assert_eq!(ciphertext.len(), plaintext.len());
    assert_ne!(ciphertext, plaintext);

    // Unregistered requester or owner and missing content all fail closed.
    let missing = content_id(0xee);
    assert_eq!(
        book.fetch(99, 1, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(1, 99, &cid),
        Err(LocatorError::UnknownTenant(99))
    );
    assert_eq!(
        book.fetch(1, 1, &missing),
        Err(LocatorError::UnknownContent(missing))
    );

    Ok(())
}

#[test]
fn offline_replay_stale_epoch_locators_rejected_even_on_same_key_rotation()
-> Result<(), Box<dyn Error>> {
    let mut book = LocatorBook::new();
    let key_v0 = bucket_key(0x41);
    let key_v2 = bucket_key(0x42);
    book.register_tenant(1, key_v0);

    let cid = content_id(0x5a);
    let plaintext: Vec<u8> = (0_u8..85_u8).collect();
    let loc_e0 = book.put(1, cid, &plaintext)?;
    assert_eq!(book.key_epoch(1), Some(0));

    // Rotating with the same key still advances epoch and invalidates epoch-0 locators.
    let epoch1 = book.rotate_key(1, key_v0)?;
    assert_eq!(epoch1, 1);
    let loc_e1 = book.locator_for(1, &cid)?;
    assert_ne!(loc_e1, loc_e0);
    assert_eq!(book.resolve(1, &loc_e0), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(1, &loc_e1), Ok(cid));

    // Rotating to a distinct key re-encrypts in place and invalidates epoch-1 locators.
    let epoch2 = book.rotate_key(1, key_v2)?;
    assert_eq!(epoch2, 2);
    let loc_e2 = book.locator_for(1, &cid)?;
    assert_ne!(loc_e2, loc_e0);
    assert_ne!(loc_e2, loc_e1);
    assert_eq!(book.resolve(1, &loc_e0), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(1, &loc_e1), Err(LocatorError::ForeignLocator));
    assert_eq!(book.resolve(1, &loc_e2), Ok(cid));
    assert_eq!(book.fetch(1, 1, &cid)?, Fetched::Plaintext(plaintext));

    Ok(())
}

#[test]
fn offline_replay_remove_cleans_reverse_locator_index_and_is_idempotent()
-> Result<(), Box<dyn Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0x51));

    let cid = content_id(0x6b);
    let payload = b"ephemeral object payload";
    let loc = book.put(1, cid, payload)?;

    assert_eq!(book.contains_content(1, &cid), Ok(true));
    assert_eq!(book.object_count(1), Ok(1));
    assert_eq!(book.tenant_ciphertext_bytes(1), Ok(payload.len()));

    assert_eq!(book.remove(1, &cid), Ok(true));
    assert_eq!(book.resolve(1, &loc), Err(LocatorError::ForeignLocator));
    assert_eq!(
        book.locator_for(1, &cid),
        Err(LocatorError::UnknownContent(cid))
    );
    assert_eq!(book.contains_content(1, &cid), Ok(false));
    assert_eq!(book.object_count(1), Ok(0));
    assert_eq!(book.tenant_ciphertext_bytes(1), Ok(0));

    // Removing an already-removed object is an idempotent no-op returning false.
    assert_eq!(book.remove(1, &cid), Ok(false));

    Ok(())
}

#[test]
fn offline_replay_register_tenant_resets_namespace_and_invalidates_prior_locators()
-> Result<(), Box<dyn Error>> {
    let mut book = LocatorBook::new();
    book.register_tenant(1, bucket_key(0x71));

    let cid = content_id(0x7c);
    let _loc_e0 = book.put(1, cid, b"before reset")?;
    let _epoch = book.rotate_key(1, bucket_key(0x72))?;
    let loc_e1 = book.locator_for(1, &cid)?;
    assert_eq!(book.key_epoch(1), Some(1));

    // Re-registering resets the namespace to epoch 0 with empty object/locator maps.
    book.register_tenant(1, bucket_key(0x73));
    assert_eq!(book.key_epoch(1), Some(0));
    assert_eq!(book.object_count(1), Ok(0));
    assert_eq!(book.total_objects(), 0);
    assert_eq!(book.total_ciphertext_bytes(), 0);
    assert_eq!(book.resolve(1, &loc_e1), Err(LocatorError::ForeignLocator));

    Ok(())
}

#[test]
fn offline_replay_deterministic_book_replay_and_quota_accounting() -> Result<(), Box<dyn Error>> {
    fn replay_sequence() -> Result<(LocatorBook, id_store::bucket_locator::Locator), Box<dyn Error>>
    {
        let mut book = LocatorBook::new();
        book.register_tenant(10, bucket_key(0xa1));
        book.register_tenant(20, bucket_key(0xb2));

        let cid_a = content_id(0x01);
        let cid_b = content_id(0x02);
        let _loc_a = book.put(10, cid_a, b"first-object-payload")?;
        let _loc_b = book.put(10, cid_b, b"second-object-payload-longer")?;
        let _loc_t20 = book.put(20, cid_a, b"tenant-20-copy")?;
        let _epoch = book.rotate_key(10, bucket_key(0xa9))?;
        let _removed = book.remove(10, &cid_a)?;
        let loc_b_after = book.locator_for(10, &cid_b)?;
        Ok((book, loc_b_after))
    }

    let (book_a, loc_a) = replay_sequence()?;
    let (book_b, loc_b) = replay_sequence()?;

    assert_eq!(loc_a, loc_b);
    assert_eq!(book_a.tenant_count(), 2);
    assert_eq!(book_b.tenant_count(), 2);
    assert_eq!(book_a.total_objects(), 2);
    assert_eq!(book_b.total_objects(), 2);
    assert_eq!(
        book_a.total_ciphertext_bytes(),
        book_b.total_ciphertext_bytes()
    );
    assert_eq!(
        book_a.total_ciphertext_bytes(),
        b"second-object-payload-longer".len() + b"tenant-20-copy".len()
    );
    assert_eq!(book_a.key_epoch(10), Some(1));
    assert_eq!(book_b.key_epoch(10), Some(1));

    let cid_b = content_id(0x02);
    assert_eq!(book_a.fetch(10, 10, &cid_b)?, book_b.fetch(10, 10, &cid_b)?);
    assert_eq!(book_a.fetch(20, 10, &cid_b)?, book_b.fetch(20, 10, &cid_b)?);

    Ok(())
}
