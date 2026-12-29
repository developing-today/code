#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::bucket_locator` (run 044521).
//!
//! Covers tenant-scoped locator resolution, co-tenant ciphertext-only leakage
//! boundaries, key-rotation epoch advancement with plaintext preservation and
//! old-locator invalidation, and object/ciphertext metering invariants.

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn owner_roundtrip_and_cotenant_isolation_hold_for_arbitrary_payloads(
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        prop_assume!(t1 != t2 && k1 != k2);
        let mut book = LocatorBook::new();
        book.register_tenant(t1, BucketKey::from_bytes(k1));
        book.register_tenant(t2, BucketKey::from_bytes(k2));

        prop_assert_eq!(book.tenant_count(), 2);
        prop_assert_eq!(book.key_epoch(t1), Some(0));

        let loc1 = book.put(t1, content, &plaintext).unwrap();
        prop_assert_eq!(book.locator_for(t1, &content), Ok(loc1));
        prop_assert_eq!(book.resolve(t1, &loc1), Ok(content));
        prop_assert_eq!(book.contains_content(t1, &content), Ok(true));
        prop_assert_eq!(book.object_count(t1), Ok(1));
        prop_assert_eq!(book.tenant_ciphertext_bytes(t1), Ok(plaintext.len()));
        prop_assert_eq!(book.total_objects(), 1);
        prop_assert_eq!(book.total_ciphertext_bytes(), plaintext.len());

        // Co-tenant cannot resolve owner's locator and only sees ciphertext on fetch.
        prop_assert_eq!(book.resolve(t2, &loc1), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(
            book.fetch(t1, t1, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        match book.fetch(t2, t1, &content).unwrap() {
            Fetched::CiphertextOnly(ct) => {
                prop_assert_eq!(ct.len(), plaintext.len());
                if !plaintext.is_empty() {
                    prop_assert_ne!(ct, plaintext);
                }
            }
            Fetched::Plaintext(_) => prop_assert!(false, "co-tenant must never receive plaintext"),
        }
    }

    #[test]
    fn key_rotation_moves_locator_invalidates_old_and_preserves_plaintext(
        tenant in any::<u64>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        prop_assume!(k1 != k2);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(k1));
        let old_loc = book.put(tenant, content, &plaintext).unwrap();

        let new_epoch = book.rotate_key(tenant, BucketKey::from_bytes(k2)).unwrap();
        prop_assert_eq!(new_epoch, 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(1));

        let new_loc = book.locator_for(tenant, &content).unwrap();
        prop_assert_ne!(new_loc, old_loc);
        prop_assert_eq!(book.resolve(tenant, &old_loc), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(tenant, &new_loc), Ok(content));
        prop_assert_eq!(
            book.fetch(tenant, tenant, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(plaintext.len()));
    }

    #[test]
    fn remove_cleans_object_and_reverse_locator_index(
        tenant in any::<u64>(),
        key in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key));
        let loc = book.put(tenant, content, &plaintext).unwrap();

        prop_assert_eq!(book.remove(tenant, &content), Ok(true));
        prop_assert_eq!(book.remove(tenant, &content), Ok(false));
        prop_assert_eq!(book.contains_content(tenant, &content), Ok(false));
        prop_assert_eq!(book.object_count(tenant), Ok(0));
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(0));
        prop_assert_eq!(book.resolve(tenant, &loc), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(
            book.locator_for(tenant, &content),
            Err(LocatorError::UnknownContent(content))
        );
    }

    #[test]
    fn unregistered_tenant_always_returns_unknown_tenant(
        tenant in any::<u64>(),
        content in any::<[u8; 32]>(),
        key in any::<[u8; 32]>(),
    ) {
        let mut book = LocatorBook::new();
        prop_assert_eq!(book.key_epoch(tenant), None);
        prop_assert_eq!(book.object_count(tenant), Err(LocatorError::UnknownTenant(tenant)));
        prop_assert_eq!(
            book.tenant_ciphertext_bytes(tenant),
            Err(LocatorError::UnknownTenant(tenant))
        );
        prop_assert_eq!(
            book.contains_content(tenant, &content),
            Err(LocatorError::UnknownTenant(tenant))
        );
        prop_assert_eq!(
            book.put(tenant, content, b"x"),
            Err(LocatorError::UnknownTenant(tenant))
        );
        prop_assert_eq!(
            book.rotate_key(tenant, BucketKey::from_bytes(key)),
            Err(LocatorError::UnknownTenant(tenant))
        );
        prop_assert_eq!(
            book.remove(tenant, &content),
            Err(LocatorError::UnknownTenant(tenant))
        );
    }
}
