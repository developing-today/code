//! Pass 6 property-based tests for `id_store::bucket_locator`
//! (Refs #10155, Refs #9136, Refs #4405).
//!
//! Validates tenant-scoped locator resolution, co-tenant ciphertext isolation,
//! key-rotation epoch advancement and in-place re-encryption preservation, and
//! metering/removal consistency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn tenant_isolation_and_ciphertext_only_fetches_hold(
        owner_id in 1_u64..1_000,
        other_offset in 1_u64..1_000,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let other_id = owner_id.wrapping_add(other_offset);
        prop_assume!(other_id != owner_id);

        let mut book = LocatorBook::new();
        book.register_tenant(owner_id, BucketKey::from_bytes(key_a));
        book.register_tenant(other_id, BucketKey::from_bytes(key_b));

        let loc = book.put(owner_id, content_id, &plaintext).unwrap();
        prop_assert_eq!(book.resolve(owner_id, &loc), Ok(content_id));
        prop_assert_eq!(book.resolve(other_id, &loc), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.locator_for(owner_id, &content_id), Ok(loc));
        prop_assert_eq!(
            book.locator_for(other_id, &content_id),
            Err(LocatorError::UnknownContent(content_id))
        );

        prop_assert_eq!(
            book.fetch(owner_id, owner_id, &content_id),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        match book.fetch(other_id, owner_id, &content_id).unwrap() {
            Fetched::CiphertextOnly(ct) => prop_assert_eq!(ct.len(), plaintext.len()),
            Fetched::Plaintext(_) => prop_assert!(false, "co-tenant must never receive plaintext"),
        }
    }

    #[test]
    fn key_rotation_invalidates_old_locators_and_preserves_plaintext(
        key_v0 in any::<[u8; 32]>(),
        key_v1 in any::<[u8; 32]>(),
        items in prop::collection::vec(
            (any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..128)),
            1..6
        ),
    ) {
        let tenant = 42_u64;
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key_v0));

        let mut stored = std::collections::BTreeMap::new();
        let mut old_locs = Vec::new();
        for (cid, body) in items {
            let loc = book.put(tenant, cid, &body).unwrap();
            stored.insert(cid, body);
            old_locs.push((cid, loc));
        }

        let expected_bytes: usize = stored.values().map(Vec::len).sum();
        prop_assert_eq!(book.object_count(tenant), Ok(stored.len()));
        prop_assert_eq!(book.total_objects(), stored.len());
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(expected_bytes));
        prop_assert_eq!(book.total_ciphertext_bytes(), expected_bytes);

        let next_epoch = book.rotate_key(tenant, BucketKey::from_bytes(key_v1)).unwrap();
        prop_assert_eq!(next_epoch, 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(1));

        for (cid, old_loc) in old_locs {
            let new_loc = book.locator_for(tenant, &cid).unwrap();
            if new_loc != old_loc {
                prop_assert_eq!(book.resolve(tenant, &old_loc), Err(LocatorError::ForeignLocator));
            }
            prop_assert_eq!(book.resolve(tenant, &new_loc), Ok(cid));
        }

        for (cid, body) in &stored {
            prop_assert_eq!(
                book.fetch(tenant, tenant, cid),
                Ok(Fetched::Plaintext(body.clone()))
            );
            prop_assert!(book.contains_content(tenant, cid).unwrap());
        }
    }

    #[test]
    fn remove_evicts_object_and_reverse_locator(
        key_bytes in any::<[u8; 32]>(),
        cid in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut book = LocatorBook::new();
        prop_assert_eq!(book.remove(99, &cid), Err(LocatorError::UnknownTenant(99)));
        book.register_tenant(1, BucketKey::from_bytes(key_bytes));
        let loc = book.put(1, cid, &payload).unwrap();

        prop_assert_eq!(book.remove(1, &cid), Ok(true));
        prop_assert_eq!(book.remove(1, &cid), Ok(false));
        prop_assert_eq!(book.object_count(1), Ok(0));
        prop_assert_eq!(book.tenant_ciphertext_bytes(1), Ok(0));
        prop_assert_eq!(book.total_objects(), 0);
        prop_assert_eq!(book.total_ciphertext_bytes(), 0);
        prop_assert_eq!(book.resolve(1, &loc), Err(LocatorError::ForeignLocator));
    }
}
