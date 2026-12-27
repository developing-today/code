#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::bucket_locator`.
//!
//! Verifies tenant-scoped locator resolution, owner plaintext vs. co-tenant
//! ciphertext-only isolation, cross-tenant locator opacity, key rotation epoch
//! advancement with old-locator invalidation, and quota/removal accounting.

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_owner_roundtrip_and_co_tenant_ciphertext_isolation(
        owner in any::<u64>(),
        co_tenant in any::<u64>(),
        owner_key_bytes in any::<[u8; 32]>(),
        co_key_bytes in any::<[u8; 32]>(),
        content in any::<ContentId>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assume!(owner != co_tenant);
        let mut book = LocatorBook::new();
        book.register_tenant(owner, BucketKey::from_bytes(owner_key_bytes));
        book.register_tenant(co_tenant, BucketKey::from_bytes(co_key_bytes));

        let locator = book.put(owner, content, &plaintext).unwrap();
        prop_assert_eq!(book.locator_for(owner, &content).unwrap(), locator);
        prop_assert_eq!(book.resolve(owner, &locator).unwrap(), content);
        prop_assert_eq!(book.resolve(co_tenant, &locator), Err(LocatorError::ForeignLocator));

        let owner_fetched = book.fetch(owner, owner, &content).unwrap();
        prop_assert_eq!(owner_fetched, Fetched::Plaintext(plaintext.clone()));

        let co_fetched = book.fetch(co_tenant, owner, &content).unwrap();
        match co_fetched {
            Fetched::CiphertextOnly(ct) => {
                prop_assert_eq!(ct.len(), plaintext.len());
            }
            Fetched::Plaintext(_) => prop_assert!(false, "co-tenant must never receive plaintext"),
        }
    }

    #[test]
    fn prop_same_content_produces_distinct_locators_across_distinct_keys(
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        content in any::<ContentId>(),
        plaintext in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        prop_assume!(t1 != t2);
        prop_assume!(k1 != k2);
        let mut book = LocatorBook::new();
        book.register_tenant(t1, BucketKey::from_bytes(k1));
        book.register_tenant(t2, BucketKey::from_bytes(k2));

        let loc1 = book.put(t1, content, &plaintext).unwrap();
        let loc2 = book.put(t2, content, &plaintext).unwrap();
        prop_assert_ne!(loc1, loc2);
        prop_assert_eq!(book.resolve(t1, &loc1).unwrap(), content);
        prop_assert_eq!(book.resolve(t2, &loc2).unwrap(), content);
        prop_assert_eq!(book.resolve(t1, &loc2), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(t2, &loc1), Err(LocatorError::ForeignLocator));
    }

    #[test]
    fn prop_rotate_key_invalidates_old_locators_and_preserves_plaintext(
        tenant in any::<u64>(),
        initial_key in any::<[u8; 32]>(),
        next_keys in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        entries in prop::collection::btree_map(
            any::<ContentId>(),
            prop::collection::vec(any::<u8>(), 0..=128),
            1..=6,
        ),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(initial_key));

        let mut old_locators = Vec::with_capacity(entries.len());
        let mut expected_bytes = 0usize;
        for (&cid, pt) in &entries {
            old_locators.push(book.put(tenant, cid, pt).unwrap());
            expected_bytes += pt.len();
        }
        prop_assert_eq!(book.key_epoch(tenant), Some(0));
        prop_assert_eq!(book.object_count(tenant).unwrap(), entries.len());
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant).unwrap(), expected_bytes);

        for (step, &kbytes) in next_keys.iter().enumerate() {
            let new_epoch = book.rotate_key(tenant, BucketKey::from_bytes(kbytes)).unwrap();
            prop_assert_eq!(new_epoch, u64::try_from(step + 1).unwrap());
            prop_assert_eq!(book.key_epoch(tenant), Some(new_epoch));

            let mut current_locators = Vec::with_capacity(entries.len());
            for (&cid, pt) in &entries {
                let loc = book.locator_for(tenant, &cid).unwrap();
                prop_assert_eq!(book.resolve(tenant, &loc).unwrap(), cid);
                prop_assert_eq!(
                    book.fetch(tenant, tenant, &cid).unwrap(),
                    Fetched::Plaintext(pt.clone())
                );
                current_locators.push(loc);
            }

            for old in &old_locators {
                if !current_locators.contains(old) {
                    prop_assert_eq!(book.resolve(tenant, old), Err(LocatorError::ForeignLocator));
                }
            }
            old_locators = current_locators;
            prop_assert_eq!(book.tenant_ciphertext_bytes(tenant).unwrap(), expected_bytes);
        }
    }

    #[test]
    fn prop_remove_and_unknown_tenant_accounting(
        tenant in any::<u64>(),
        unknown in any::<u64>(),
        key_bytes in any::<[u8; 32]>(),
        content in any::<ContentId>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(tenant != unknown);
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key_bytes));

        prop_assert_eq!(book.tenant_count(), 1);
        prop_assert_eq!(book.object_count(unknown), Err(LocatorError::UnknownTenant(unknown)));
        prop_assert_eq!(
            book.contains_content(unknown, &content),
            Err(LocatorError::UnknownTenant(unknown))
        );

        let loc = book.put(tenant, content, &plaintext).unwrap();
        prop_assert!(book.contains_content(tenant, &content).unwrap());
        prop_assert_eq!(book.total_objects(), 1);
        prop_assert_eq!(book.total_ciphertext_bytes(), plaintext.len());

        prop_assert!(book.remove(tenant, &content).unwrap());
        prop_assert!(!book.remove(tenant, &content).unwrap());
        prop_assert!(!book.contains_content(tenant, &content).unwrap());
        prop_assert_eq!(book.resolve(tenant, &loc), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.total_objects(), 0);
        prop_assert_eq!(book.total_ciphertext_bytes(), 0);
    }
}
