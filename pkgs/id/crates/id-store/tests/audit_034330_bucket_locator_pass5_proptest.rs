//! Pass 5 property-based audit suite for `id_store::bucket_locator` (run `034330`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T03:43:30Z
//! - Local timestamp: 2026-12-30T21:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T03:43:30Z|2026-12-30T21:43:30-06:00`
//! - Refs: #10155

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_multi_tenant_isolation_and_ciphertext_only_co_tenant_fetch(
        t_a in 1u64..=10_000,
        t_b in 10_001u64..=20_000,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        plaintext in prop::collection::vec(any::<u8>(), 0..=160),
    ) {
        prop_assume!(key_a != key_b);
        let mut book = LocatorBook::new();
        book.register_tenant(t_a, BucketKey::from_bytes(key_a));
        book.register_tenant(t_b, BucketKey::from_bytes(key_b));

        let loc_a = book.put(t_a, content, &plaintext).map_err(err_case)?;
        let loc_b = book.put(t_b, content, &plaintext).map_err(err_case)?;

        // Same canonical content under distinct tenant keys yields distinct locators.
        prop_assert_ne!(loc_a, loc_b);
        prop_assert_eq!(book.resolve(t_a, &loc_a).map_err(err_case)?, content);
        prop_assert_eq!(book.resolve(t_b, &loc_b).map_err(err_case)?, content);

        // Cross-tenant resolution is always refused with ForeignLocator.
        prop_assert_eq!(book.resolve(t_a, &loc_b), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(t_b, &loc_a), Err(LocatorError::ForeignLocator));

        // Owner sees plaintext; co-tenant sees ciphertext of identical byte length.
        prop_assert_eq!(
            book.fetch(t_a, t_a, &content).map_err(err_case)?,
            Fetched::Plaintext(plaintext.clone())
        );
        match book.fetch(t_b, t_a, &content).map_err(err_case)? {
            Fetched::CiphertextOnly(ct) => {
                prop_assert_eq!(ct.len(), plaintext.len());
            }
            Fetched::Plaintext(_) => {
                return Err(TestCaseError::fail("co-tenant received plaintext"));
            }
        }
    }

    #[test]
    fn prop_key_rotation_advances_epoch_invalidates_old_locators_and_preserves_plaintext(
        tenant in 1u64..=1_000,
        init_key in any::<[u8; 32]>(),
        rot_keys in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        items in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..=96)), 1..=6),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(tenant, BucketKey::from_bytes(init_key));
        prop_assert_eq!(book.key_epoch(tenant), Some(0));

        // Deduplicate by content ID (last write wins).
        let mut expected = std::collections::BTreeMap::new();
        let mut prev_locators = Vec::new();
        for (cid, pt) in items {
            let loc = book.put(tenant, cid, &pt).map_err(err_case)?;
            expected.insert(cid, pt);
            prev_locators.push(loc);
        }

        let expected_count = expected.len();
        let expected_bytes: usize = expected.values().map(Vec::len).sum();
        prop_assert_eq!(book.object_count(tenant).map_err(err_case)?, expected_count);
        prop_assert_eq!(book.tenant_ciphertext_bytes(tenant).map_err(err_case)?, expected_bytes);

        let mut expected_epoch = 0u64;
        for next_key in rot_keys {
            let new_epoch = book
                .rotate_key(tenant, BucketKey::from_bytes(next_key))
                .map_err(err_case)?;
            expected_epoch += 1;
            prop_assert_eq!(new_epoch, expected_epoch);
            prop_assert_eq!(book.key_epoch(tenant), Some(expected_epoch));

            // Every previous-epoch locator must stop resolving.
            for old_loc in &prev_locators {
                prop_assert_eq!(book.resolve(tenant, old_loc), Err(LocatorError::ForeignLocator));
            }

            // Every canonical content ID survives intact and decrypts identically.
            prev_locators.clear();
            for (cid, pt) in &expected {
                let loc = book.locator_for(tenant, cid).map_err(err_case)?;
                prop_assert_eq!(book.resolve(tenant, &loc).map_err(err_case)?, *cid);
                prop_assert_eq!(
                    book.fetch(tenant, tenant, cid).map_err(err_case)?,
                    Fetched::Plaintext(pt.clone())
                );
                prev_locators.push(loc);
            }
            prop_assert_eq!(book.object_count(tenant).map_err(err_case)?, expected_count);
            prop_assert_eq!(book.tenant_ciphertext_bytes(tenant).map_err(err_case)?, expected_bytes);
        }
    }

    #[test]
    fn prop_remove_overwrite_and_re_register_accounting_invariants(
        t1 in 1u64..=500,
        t2 in 501u64..=1_000,
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        cid1 in any::<[u8; 32]>(),
        cid2 in any::<[u8; 32]>(),
        p1 in prop::collection::vec(any::<u8>(), 1..=64),
        p1_updated in prop::collection::vec(any::<u8>(), 1..=96),
        p2 in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(t1, BucketKey::from_bytes(k1));
        book.register_tenant(t2, BucketKey::from_bytes(k2));
        prop_assert_eq!(book.tenant_count(), 2);

        let loc1 = book.put(t1, cid1, &p1).map_err(err_case)?;
        let loc1_again = book.put(t1, cid1, &p1_updated).map_err(err_case)?;
        prop_assert_eq!(loc1, loc1_again);
        prop_assert_eq!(book.object_count(t1).map_err(err_case)?, 1);
        prop_assert_eq!(book.tenant_ciphertext_bytes(t1).map_err(err_case)?, p1_updated.len());

        let _loc2 = book.put(t2, cid2, &p2).map_err(err_case)?;
        prop_assert_eq!(book.total_objects(), 2);
        prop_assert_eq!(book.total_ciphertext_bytes(), p1_updated.len() + p2.len());

        // Remove returns true once, then false, and invalidates locator.
        prop_assert!(book.contains_content(t1, &cid1).map_err(err_case)?);
        prop_assert!(book.remove(t1, &cid1).map_err(err_case)?);
        prop_assert!(!book.remove(t1, &cid1).map_err(err_case)?);
        prop_assert!(!book.contains_content(t1, &cid1).map_err(err_case)?);
        prop_assert_eq!(book.resolve(t1, &loc1), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.total_objects(), 1);
        prop_assert_eq!(book.total_ciphertext_bytes(), p2.len());

        // Re-registering t2 resets epoch to 0 and clears prior objects.
        let _ = book.rotate_key(t2, BucketKey::from_bytes(k1)).map_err(err_case)?;
        prop_assert_eq!(book.key_epoch(t2), Some(1));
        book.register_tenant(t2, BucketKey::from_bytes(k2));
        prop_assert_eq!(book.key_epoch(t2), Some(0));
        prop_assert_eq!(book.object_count(t2).map_err(err_case)?, 0);
        prop_assert_eq!(book.total_objects(), 0);
        prop_assert_eq!(book.total_ciphertext_bytes(), 0);
    }

    #[test]
    fn prop_unknown_tenant_and_unknown_content_error_surfaces(
        known in 1u64..=100,
        unknown in 101u64..=200,
        key in any::<[u8; 32]>(),
        cid in any::<[u8; 32]>(),
    ) {
        let mut book = LocatorBook::new();
        book.register_tenant(known, BucketKey::from_bytes(key));

        prop_assert_eq!(book.key_epoch(unknown), None);
        prop_assert_eq!(book.object_count(unknown), Err(LocatorError::UnknownTenant(unknown)));
        prop_assert_eq!(
            book.tenant_ciphertext_bytes(unknown),
            Err(LocatorError::UnknownTenant(unknown))
        );
        prop_assert_eq!(
            book.contains_content(unknown, &cid),
            Err(LocatorError::UnknownTenant(unknown))
        );
        prop_assert_eq!(book.remove(unknown, &cid), Err(LocatorError::UnknownTenant(unknown)));
        prop_assert_eq!(book.put(unknown, cid, b"x"), Err(LocatorError::UnknownTenant(unknown)));
        prop_assert_eq!(
            book.rotate_key(unknown, BucketKey::from_bytes(key)),
            Err(LocatorError::UnknownTenant(unknown))
        );

        // Fetch checks requester registration before owner lookup.
        prop_assert_eq!(
            book.fetch(unknown, known, &cid),
            Err(LocatorError::UnknownTenant(unknown))
        );
        prop_assert_eq!(
            book.fetch(known, unknown, &cid),
            Err(LocatorError::UnknownTenant(unknown))
        );
        prop_assert_eq!(
            book.fetch(known, known, &cid),
            Err(LocatorError::UnknownContent(cid))
        );
        prop_assert_eq!(
            book.locator_for(known, &cid),
            Err(LocatorError::UnknownContent(cid))
        );
    }
}
