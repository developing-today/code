#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::bucket_locator`.
//!
//! Verifies tenant-scoped locator resolution, owner-vs-co-tenant fetch
//! isolation, key-rotation re-derivation and plaintext preservation,
//! removal cleanup, and unregistered-tenant error handling.

use std::collections::BTreeMap;

use id_store::bucket_locator::{BucketKey, ContentId, Fetched, LocatorBook, LocatorError};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=160)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn put_resolve_fetch_roundtrip_and_tenant_isolation(
        owner in any::<u64>(),
        delta in 1u64..=10_000u64,
        owner_key in arb_id32(),
        other_key in arb_id32(),
        content in arb_id32(),
        plaintext in arb_payload(),
    ) {
        let other = owner.wrapping_add(delta);
        prop_assume!(owner != other);

        let mut book = LocatorBook::new();
        book.register_tenant(owner, BucketKey::from_bytes(owner_key));
        book.register_tenant(other, BucketKey::from_bytes(other_key));

        prop_assert_eq!(book.tenant_count(), 2);
        prop_assert_eq!(book.key_epoch(owner), Some(0));
        prop_assert_eq!(book.key_epoch(other), Some(0));

        let loc = book.put(owner, content, &plaintext).unwrap();
        prop_assert_eq!(book.locator_for(owner, &content), Ok(loc));
        prop_assert_eq!(book.resolve(owner, &loc), Ok(content));
        prop_assert_eq!(book.resolve(other, &loc), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.contains_content(owner, &content), Ok(true));
        prop_assert_eq!(book.contains_content(other, &content), Ok(false));

        prop_assert_eq!(
            book.fetch(owner, owner, &content),
            Ok(Fetched::Plaintext(plaintext.clone()))
        );
        match book.fetch(other, owner, &content) {
            Ok(Fetched::CiphertextOnly(ct)) => {
                prop_assert_eq!(ct.len(), plaintext.len());
            }
            other_res => {
                prop_assert!(false, "expected CiphertextOnly for co-tenant, got {other_res:?}");
            }
        }

        prop_assert_eq!(book.object_count(owner), Ok(1));
        prop_assert_eq!(book.object_count(other), Ok(0));
        prop_assert_eq!(book.total_objects(), 1);
        prop_assert_eq!(book.tenant_ciphertext_bytes(owner), Ok(plaintext.len()));
        prop_assert_eq!(book.total_ciphertext_bytes(), plaintext.len());
    }

    #[test]
    fn rotate_key_preserves_content_ids_and_plaintext_and_invalidates_old_locators(
        tenant in any::<u64>(),
        key_v0 in arb_id32(),
        key_v1 in arb_id32(),
        entries in prop::collection::vec((arb_id32(), arb_payload()), 1..=6),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key_v0));

        let mut expected: BTreeMap<ContentId, Vec<u8>> = BTreeMap::new();
        let mut old_locators: BTreeMap<ContentId, _> = BTreeMap::new();
        for (content, payload) in entries {
            let loc = book.put(tenant, content, &payload).unwrap();
            expected.insert(content, payload);
            old_locators.insert(content, loc);
        }

        let new_epoch = book.rotate_key(tenant, BucketKey::from_bytes(key_v1)).unwrap();
        prop_assert_eq!(new_epoch, 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(1));
        prop_assert_eq!(book.object_count(tenant), Ok(expected.len()));

        let total_bytes: usize = expected.values().map(Vec::len).sum();
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(total_bytes));

        for (content, payload) in &expected {
            let old_loc = old_locators[content];
            let new_loc = book.locator_for(tenant, content).unwrap();
            prop_assert_eq!(book.resolve(tenant, &new_loc), Ok(*content));
            if old_loc != new_loc {
                prop_assert_eq!(book.resolve(tenant, &old_loc), Err(LocatorError::ForeignLocator));
            }
            prop_assert_eq!(
                book.fetch(tenant, tenant, content),
                Ok(Fetched::Plaintext(payload.clone()))
            );
        }
    }

    #[test]
    fn remove_cleans_up_object_reverse_locator_and_accounting(
        tenant in any::<u64>(),
        key in arb_id32(),
        entries in prop::collection::vec((arb_id32(), arb_payload()), 1..=8),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key));

        let mut remaining: BTreeMap<ContentId, Vec<u8>> = BTreeMap::new();
        let mut locators: BTreeMap<ContentId, _> = BTreeMap::new();
        for (content, payload) in entries {
            let loc = book.put(tenant, content, &payload).unwrap();
            remaining.insert(content, payload);
            locators.insert(content, loc);
        }

        let keys: Vec<ContentId> = remaining.keys().copied().collect();
        for content in keys {
            let loc = locators[&content];
            prop_assert_eq!(book.remove(tenant, &content), Ok(true));
            prop_assert_eq!(book.remove(tenant, &content), Ok(false));
            remaining.remove(&content);

            prop_assert_eq!(book.contains_content(tenant, &content), Ok(false));
            prop_assert_eq!(
                book.locator_for(tenant, &content),
                Err(LocatorError::UnknownContent(content))
            );
            prop_assert_eq!(book.resolve(tenant, &loc), Err(LocatorError::ForeignLocator));
            prop_assert_eq!(book.object_count(tenant), Ok(remaining.len()));
            let rem_bytes: usize = remaining.values().map(Vec::len).sum();
            prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(rem_bytes));
        }

        prop_assert_eq!(book.total_objects(), 0);
        prop_assert_eq!(book.total_ciphertext_bytes(), 0);
    }

    #[test]
    fn unregistered_tenant_rejected_across_operations(
        missing in any::<u64>(),
        content in arb_id32(),
        key in arb_id32(),
    ) {
        let mut book = LocatorBook::new();
        prop_assert_eq!(book.key_epoch(missing), None);
        prop_assert_eq!(book.object_count(missing), Err(LocatorError::UnknownTenant(missing)));
        prop_assert_eq!(
            book.tenant_ciphertext_bytes(missing),
            Err(LocatorError::UnknownTenant(missing))
        );
        prop_assert_eq!(
            book.contains_content(missing, &content),
            Err(LocatorError::UnknownTenant(missing))
        );
        prop_assert_eq!(book.remove(missing, &content), Err(LocatorError::UnknownTenant(missing)));
        prop_assert_eq!(
            book.put(missing, content, b"hello"),
            Err(LocatorError::UnknownTenant(missing))
        );
        prop_assert_eq!(
            book.locator_for(missing, &content),
            Err(LocatorError::UnknownTenant(missing))
        );
        prop_assert_eq!(
            book.fetch(missing, missing, &content),
            Err(LocatorError::UnknownTenant(missing))
        );
        prop_assert_eq!(
            book.rotate_key(missing, BucketKey::from_bytes(key)),
            Err(LocatorError::UnknownTenant(missing))
        );
    }
}
