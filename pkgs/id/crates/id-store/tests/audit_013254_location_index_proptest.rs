//! Property-based tests for `id_store::location_index` (run `013254`, Refs #10255, Refs #9115, Refs #10200).
//!
//! Covers `AccessClass`/`LocationState`/`TombstoneKind` token round-trips,
//! `LocationAssertion` CBOR value round-trips, `LocationTombstoneV1` sign/verify/decode
//! and tamper rejection, incremental fold vs. shuffled `LocationIndex::rebuild`
//! equivalence, delete-dominates-stale monotonicity, and scope/order guards.

mod vfs_fixture;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationAssertion, LocationIndex, LocationIndexError, LocationState,
    LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::vfs_projector::FoldRecord;
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, TENANT, located};

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn tombstone_kind_strategy() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

fn valid_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._/-]{1,24}".prop_map(String::from)
}

fn sample_locator(idx: usize) -> Result<TypedLocator, String> {
    let raw = match idx % 3 {
        0 => "r2/atlas/corpus/blobs/item",
        1 => "laptop/atlas-01/home/user/docs/file.txt",
        _ => "drive/atlas/1A2bFixture/https://drive.google.com/file/d/1A2bFixture/view",
    };
    TypedLocator::parse_tagged(raw).map_err(|err| err.to_string())
}

proptest! {
    #[test]
    fn access_class_location_state_and_tombstone_kind_token_roundtrip(bad in "[a-z_]{1,20}") {
        for class in [AccessClass::Public, AccessClass::Scope, AccessClass::StoredUnverified] {
            prop_assert_eq!(AccessClass::from_token(class.token()), Ok(class));
        }
        if !matches!(bad.as_str(), "public" | "scope" | "stored_unverified") {
            prop_assert!(matches!(
                AccessClass::from_token(&bad),
                Err(LocationIndexError::Field { field: "access_class", .. })
            ), "expected Err");
        }

        for state in [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ] {
            prop_assert_eq!(LocationState::from_token(state.token()), Ok(state));
        }
        if !matches!(bad.as_str(), "fresh" | "stale" | "deleted" | "unverified") {
            prop_assert!(matches!(
                LocationState::from_token(&bad),
                Err(LocationIndexError::Field { field: "state", .. })
            ), "expected Err");
        }

        for kind in [TombstoneKind::Stale, TombstoneKind::Delete] {
            prop_assert_eq!(TombstoneKind::from_token(kind.token()), Ok(kind));
        }
        if !matches!(bad.as_str(), "stale" | "delete") {
            prop_assert!(matches!(
                TombstoneKind::from_token(&bad),
                Err(LocationIndexError::Field { field: "kind", .. })
            ), "expected Err");
        }
    }

    #[test]
    fn location_assertion_value_roundtrip_preserves_all_fields(
        seed in any::<[u8; 8]>(),
        loc_idx in 0usize..3usize,
        class in access_class_strategy(),
        observed_at in any::<u64>(),
        ns in valid_label_strategy(),
        tenant in valid_label_strategy(),
        signer in valid_label_strategy(),
        occ in prop::option::of(valid_label_strategy()),
        ver in prop::option::of(valid_label_strategy()),
    ) {
        let Ok(content_id) = ContentId::of_bytes(HashProfile::RawBlake3_256, &seed) else {
            return Err(TestCaseError::fail("failed to compute ContentId"));
        };
        let Ok(locator) = sample_locator(loc_idx) else {
            return Err(TestCaseError::fail("failed to parse TypedLocator"));
        };
        let assertion = LocationAssertion {
            content_id,
            occurrence_ref: occ,
            source_version_ref: ver,
            locator,
            namespace_id: ns,
            tenant_scope: tenant,
            observed_at,
            access_class: class,
            signer,
        };
        let Ok(val) = assertion.to_value() else {
            return Err(TestCaseError::fail("LocationAssertion::to_value failed"));
        };
        let Ok(decoded) = LocationAssertion::from_value(&val) else {
            return Err(TestCaseError::fail("LocationAssertion::from_value failed"));
        };
        prop_assert_eq!(decoded, assertion);
    }

    #[test]
    fn location_tombstone_sign_verify_decode_and_tamper_rejection(
        key_bytes in any::<[u8; 32]>(),
        content_seed in any::<[u8; 8]>(),
        loc_idx in 0usize..3usize,
        kind in tombstone_kind_strategy(),
        basis in 0u64..1000u64,
        sequence in 0u64..1000u64,
        observed_at in any::<u64>(),
        flip_byte in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let Ok(content_id) = ContentId::of_bytes(HashProfile::RawBlake3_256, &content_seed) else {
            return Err(TestCaseError::fail("failed to compute ContentId"));
        };
        let Ok(locator) = sample_locator(loc_idx) else {
            return Err(TestCaseError::fail("failed to parse TypedLocator"));
        };
        let body = TombstoneBodyV1 {
            basis_generation: basis,
            content_id,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator,
            namespace_id: NAMESPACE.to_owned(),
            observed_at,
            sequence,
            signer_id: "auditor".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let Ok(signed) = LocationTombstoneV1::sign(body, &key) else {
            return Err(TestCaseError::fail("LocationTombstoneV1::sign failed"));
        };
        prop_assert!(signed.verify().is_ok());

        let Ok(bytes) = signed.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes failed"));
        };
        let Ok(decoded) = LocationTombstoneV1::decode(&bytes) else {
            return Err(TestCaseError::fail("LocationTombstoneV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Flipping any signature byte must fail verify().
        let mut tampered = signed;
        tampered.signature[flip_byte % 64] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn location_index_incremental_fold_matches_shuffled_rebuild_and_delete_dominates_stale(
        slot_a in 0usize..10usize,
        slot_b in 0usize..10usize,
        class_a in 0usize..3usize,
        class_b in 0usize..3usize,
    ) {
        let dispatch = ProfileDispatch::default();
        let mut producer = Producer::new();
        let item_a = located(slot_a, class_a, 1_700_000_001_000, false);
        let item_b = located(slot_b, class_b, 1_700_000_002_000, false);

        let r0 = producer.snapshot(&[item_a.clone(), item_b.clone()]);
        let r1 = producer.tombstone(TombstoneKind::Delete, &item_a);
        let r2 = producer.tombstone(TombstoneKind::Stale, &item_a);

        let mut snapshots = Vec::new();
        let mut tombstones = Vec::new();
        let Ok(mut index) = LocationIndex::new(NAMESPACE, TENANT) else {
            return Err(TestCaseError::fail("LocationIndex::new failed"));
        };

        for rec in [r0, r1, r2] {
            match rec {
                FoldRecord::Snapshot(env) => {
                    let Ok(_) = index.apply_snapshot(&env, &dispatch) else {
                        return Err(TestCaseError::fail("apply_snapshot failed"));
                    };
                    snapshots.push(env);
                }
                FoldRecord::Tombstone(tomb) => {
                    let Ok(()) = index.apply_tombstone(&tomb) else {
                        return Err(TestCaseError::fail("apply_tombstone failed"));
                    };
                    tombstones.push(tomb);
                }
            }
        }

        // Delete followed by Stale must keep the location Deleted.
        let Ok(loc_a) = TypedLocator::parse_tagged(&item_a.locator) else {
            return Err(TestCaseError::fail("TypedLocator::parse_tagged failed"));
        };
        let Some(entry_a) = index.entry(&item_a.content, &loc_a) else {
            return Err(TestCaseError::fail("expected entry for item_a"));
        };
        prop_assert_eq!(entry_a.state, LocationState::Deleted);

        // Shuffled rebuild must equal incremental fold exactly.
        let mut rev_tombstones = tombstones.clone();
        rev_tombstones.reverse();
        let Ok(rebuilt) = LocationIndex::rebuild(
            NAMESPACE,
            TENANT,
            &snapshots,
            &rev_tombstones,
            &dispatch,
        ) else {
            return Err(TestCaseError::fail("LocationIndex::rebuild failed"));
        };
        prop_assert_eq!(&rebuilt, &index);

        // Persisted CBOR round-trip preserves exact index state when last event is a tombstone.
        let Ok(encoded) = index.encode() else {
            return Err(TestCaseError::fail("LocationIndex::encode failed"));
        };
        let Ok(decoded) = LocationIndex::decode(&encoded) else {
            return Err(TestCaseError::fail("LocationIndex::decode failed"));
        };
        prop_assert_eq!(decoded, index);

        // Replaying an already-applied tombstone must fail with OutOfOrder.
        if let Some(first_tomb) = tombstones.first() {
            let mut replay = rebuilt;
            prop_assert!(matches!(
                replay.apply_tombstone(first_tomb),
                Err(LocationIndexError::OutOfOrder)
            ));
        }
    }

    #[test]
    fn location_index_rejects_wrong_scope_snapshot(slot in 0usize..10usize) {
        let dispatch = ProfileDispatch::default();
        let mut producer = Producer::new();
        let item = located(slot, 0, 1_700_000_010_000, false);
        let rec = producer.snapshot(&[item]);

        let Ok(mut wrong_scope) = LocationIndex::new("other-namespace", TENANT) else {
            return Err(TestCaseError::fail("LocationIndex::new failed"));
        };
        if let FoldRecord::Snapshot(env) = rec {
            prop_assert!(matches!(
                wrong_scope.apply_snapshot(&env, &dispatch),
                Err(LocationIndexError::ScopeMismatch)
            ));
        }
    }
}
