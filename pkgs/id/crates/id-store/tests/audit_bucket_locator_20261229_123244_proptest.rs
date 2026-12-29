#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::bucket_locator`.
//!
//! Producer batch: `id-store-audit-bucket-locator-20261229-123244-v1` (Refs #10155).

use std::collections::BTreeMap;

use id_store::bucket_locator::{
    BucketKey, Fetched, LocatorBook, LocatorError, TenantId,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        Just(Vec::new()),
        prop::collection::vec(any::<u8>(), 1..=31),
        prop::collection::vec(any::<u8>(), 32..=32),
        prop::collection::vec(any::<u8>(), 33..=96),
    ]
}

proptest! {
    #[test]
    fn put_resolve_and_owner_fetch_roundtrip_across_block_boundaries(
        tenant in any::<TenantId>(),
        key_bytes in arb_id(),
        content in arb_id(),
        plaintext in arb_payload(),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(key_bytes));
        prop_assert_eq!(book.tenant_count(), 1);
        prop_assert_eq!(book.key_epoch(tenant), Some(0));

        let Ok(loc) = book.put(tenant, content, &plaintext) else {
            prop_assert!(false, "put for registered tenant must succeed");
            return Ok(());
        };
        prop_assert_eq!(book.locator_for(tenant, &content), Ok(loc));
        prop_assert_eq!(book.resolve(tenant, &loc), Ok(content));
        prop_assert_eq!(book.contains_content(tenant, &content), Ok(true));
        prop_assert_eq!(book.object_count(tenant), Ok(1));
        prop_assert_eq!(book.total_objects(), 1);
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant), Ok(plaintext.len()));
        prop_assert_eq!(book.total_ciphertext_bytes(), plaintext.len());
        prop_assert_eq!(
            book.fetch(tenant, tenant, &content),
            Ok(Fetched::Plaintext(plaintext))
        );
    }

    #[test]
    fn co_tenant_isolation_blocks_foreign_resolution_and_returns_ciphertext_only(
        key_a in arb_id(),
        key_b in arb_id(),
        content in arb_id(),
        plaintext in prop::collection::vec(any::<u8>(), 1..=96),
    ) {
        prop_assume!(key_a != key_b);
        let mut book = LocatorBook::new();
        book.register_tenant(1, BucketKey::from_bytes(key_a));
        book.register_tenant(2, BucketKey::from_bytes(key_b));

        let Ok(loc_a) = book.put(1, content, &plaintext) else {
            prop_assert!(false, "put tenant 1 must succeed");
            return Ok(());
        };
        let Ok(loc_b) = book.put(2, content, &plaintext) else {
            prop_assert!(false, "put tenant 2 must succeed");
            return Ok(());
        };

        prop_assert_ne!(loc_a.as_bytes(), loc_b.as_bytes());
        prop_assert_eq!(book.resolve(2, &loc_a), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(1, &loc_b), Err(LocatorError::ForeignLocator));

        let fetched_by_b = book.fetch(2, 1, &content);
        let fetched_by_a = book.fetch(1, 2, &content);
        match (fetched_by_b, fetched_by_a) {
            (Ok(Fetched::CiphertextOnly(ct_a)), Ok(Fetched::CiphertextOnly(ct_b))) => {
                prop_assert_eq!(ct_a.len(), plaintext.len());
                prop_assert_eq!(ct_b.len(), plaintext.len());
                prop_assert_ne!(ct_a, ct_b);
            }
            _ => prop_assert!(false, "co-tenant fetch must return CiphertextOnly"),
        }
    }

    #[test]
    fn key_rotation_moves_locators_rekeys_ciphertext_and_preserves_content_ids(
        init_key in arb_id(),
        rot_keys in prop::collection::vec(arb_id(), 1..=4),
        entries in prop::collection::btree_map(arb_id(), arb_payload(), 1..=5),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(7, BucketKey::from_bytes(init_key));

        let mut prev_locators = BTreeMap::new();
        let mut expected_bytes = 0usize;
        for (&content, pt) in &entries {
            let Ok(loc) = book.put(7, content, pt) else {
                prop_assert!(false, "put must succeed");
                return Ok(());
            };
            prev_locators.insert(content, loc);
            expected_bytes += pt.len();
        }

        for (step_idx, next_key_bytes) in rot_keys.into_iter().enumerate() {
            let expected_epoch = u64::try_from(step_idx).unwrap_or(0) + 1;
            prop_assert_eq!(
                book.rotate_key(7, BucketKey::from_bytes(next_key_bytes)),
                Ok(expected_epoch)
            );
            prop_assert_eq!(book.key_epoch(7), Some(expected_epoch));
            prop_assert_eq!(book.object_count(7), Ok(entries.len()));
            prop_assert_eq!(book.tenant_ciphertext_bytes(7), Ok(expected_bytes));

            let mut next_locators = BTreeMap::new();
            for (&content, pt) in &entries {
                let old_loc = prev_locators[&content];
                let Ok(new_loc) = book.locator_for(7, &content) else {
                    prop_assert!(false, "locator_for must succeed after rotation");
                    return Ok(());
                };
                prop_assert_ne!(new_loc, old_loc);
                prop_assert_eq!(book.resolve(7, &old_loc), Err(LocatorError::ForeignLocator));
                prop_assert_eq!(book.resolve(7, &new_loc), Ok(content));
                prop_assert_eq!(book.fetch(7, 7, &content), Ok(Fetched::Plaintext(pt.clone())));
                next_locators.insert(content, new_loc);
            }
            prev_locators = next_locators;
        }
    }

    #[test]
    fn remove_cleans_object_locator_and_accounting_idempotently(
        key_bytes in arb_id(),
        content in arb_id(),
        plaintext in arb_payload(),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(42, BucketKey::from_bytes(key_bytes));

        let Ok(loc) = book.put(42, content, &plaintext) else {
            prop_assert!(false, "put must succeed");
            return Ok(());
        };
        prop_assert_eq!(book.remove(42, &content), Ok(true));
        prop_assert_eq!(book.remove(42, &content), Ok(false));
        prop_assert_eq!(book.contains_content(42, &content), Ok(false));
        prop_assert_eq!(book.object_count(42), Ok(0));
        prop_assert_eq!(book.total_objects(), 0);
        prop_assert_eq!(book.tenant_ciphertext_bytes(42), Ok(0));
        prop_assert_eq!(book.total_ciphertext_bytes(), 0);
        prop_assert_eq!(book.locator_for(42, &content), Err(LocatorError::UnknownContent(content)));
        prop_assert_eq!(book.resolve(42, &loc), Err(LocatorError::ForeignLocator));
    }

    #[test]
    fn multi_tenant_quota_accounting_matches_per_tenant_sums(
        t1_entries in prop::collection::btree_map(arb_id(), arb_payload(), 0..=4),
        t2_entries in prop::collection::btree_map(arb_id(), arb_payload(), 0..=4),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(10, BucketKey::from_bytes([1u8; 32]));
        book.register_tenant(20, BucketKey::from_bytes([2u8; 32]));

        let mut bytes_1 = 0usize;
        for (cid, pt) in &t1_entries {
            prop_assert!(book.put(10, *cid, pt).is_ok());
            bytes_1 += pt.len();
        }
        let mut bytes_2 = 0usize;
        for (cid, pt) in &t2_entries {
            prop_assert!(book.put(20, *cid, pt).is_ok());
            bytes_2 += pt.len();
        }

        prop_assert_eq!(book.tenant_count(), 2);
        prop_assert_eq!(book.object_count(10), Ok(t1_entries.len()));
        prop_assert_eq!(book.object_count(20), Ok(t2_entries.len()));
        prop_assert_eq!(book.total_objects(), t1_entries.len() + t2_entries.len());
        prop_assert_eq!(book.tenant_ciphertext_bytes(10), Ok(bytes_1));
        prop_assert_eq!(book.tenant_ciphertext_bytes(20), Ok(bytes_2));
        prop_assert_eq!(book.total_ciphertext_bytes(), bytes_1 + bytes_2);
    }

    #[test]
    fn unregistered_tenant_rejects_all_operations_with_non_empty_display(
        missing_tenant in any::<TenantId>(),
        content in arb_id(),
    ) {
        let mut book = LocatorBook::new();
        prop_assert_eq!(book.key_epoch(missing_tenant), None);
        prop_assert_eq!(book.object_count(missing_tenant), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.tenant_ciphertext_bytes(missing_tenant), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.contains_content(missing_tenant, &content), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.remove(missing_tenant, &content), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.put(missing_tenant, content, b"hi"), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.locator_for(missing_tenant, &content), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(book.fetch(missing_tenant, missing_tenant, &content), Err(LocatorError::UnknownTenant(missing_tenant)));
        prop_assert_eq!(
            book.rotate_key(missing_tenant, BucketKey::from_bytes([0u8; 32])),
            Err(LocatorError::UnknownTenant(missing_tenant))
        );

        let errs: [LocatorError; 3] = [
            LocatorError::UnknownTenant(missing_tenant),
            LocatorError::UnknownContent(content),
            LocatorError::ForeignLocator,
        ];
        for err in errs {
            let err_text = format!("{err}");
            prop_assert!(!err_text.is_empty());
        }
    }
}
