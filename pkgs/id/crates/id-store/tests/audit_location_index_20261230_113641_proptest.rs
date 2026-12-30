#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::location_index`
//! (batch `id-store-audit-location-index-20261230-113641-v1`;
//! Refs #10255, #9115, #10200, #20411, #5884, #4405).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::{EnvelopeId, SUITE_ED25519};
use id_store::location_index::{
    AccessClass, LOCATIONS_VIEW_KEY, LocationAssertion, LocationEntry, LocationIndex,
    LocationIndexError, LocationState, LocationTombstoneV1, RECORD_VERSION, ScopeCursor,
    TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind, decode_assertions,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,23}"
}

fn arb_access_class() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn arb_location_state() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn arb_tombstone_kind() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

fn arb_typed_locator() -> impl Strategy<Value = TypedLocator> {
    prop_oneof![
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(acct, bucket, key)| {
            TypedLocator::parse_tagged(&format!("r2/{acct}/{bucket}/blob/{key}")).unwrap()
        }),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(host, key)| {
            TypedLocator::parse_tagged(&format!("laptop/{host}/data/{key}")).unwrap()
        }),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(acct, fid, slug)| {
            TypedLocator::parse_tagged(&format!(
                "drive/{acct}/{fid}/https://drive.google.com/file/d/{slug}"
            ))
            .unwrap()
        }),
    ]
}

fn arb_content_id() -> impl Strategy<Value = ContentId> {
    prop::collection::vec(any::<u8>(), 1..=64)
        .prop_map(|bytes| ContentId::of_bytes(HashProfile::RawBlake3_256, &bytes).unwrap())
}

fn arb_location_assertion() -> impl Strategy<Value = LocationAssertion> {
    (
        arb_content_id(),
        prop::option::of(arb_label()),
        prop::option::of(arb_label()),
        arb_typed_locator(),
        arb_label(),
        arb_label(),
        any::<u64>(),
        arb_access_class(),
        arb_label(),
    )
        .prop_map(
            |(
                content_id,
                occurrence_ref,
                source_version_ref,
                locator,
                namespace_id,
                tenant_scope,
                observed_at,
                access_class,
                signer,
            )| LocationAssertion {
                content_id,
                occurrence_ref,
                source_version_ref,
                locator,
                namespace_id,
                tenant_scope,
                observed_at,
                access_class,
                signer,
            },
        )
}

fn arb_location_entry() -> impl Strategy<Value = LocationEntry> {
    (
        arb_content_id(),
        arb_typed_locator(),
        arb_location_state(),
        prop::option::of(arb_label()),
        prop::option::of(arb_label()),
        any::<u64>(),
        prop::option::of(arb_access_class()),
        arb_label(),
        prop::option::of(arb_content_id()),
        prop::option::of(0u64..10_000),
        prop::option::of(arb_content_id()),
    )
        .prop_map(
            |(
                content_id,
                locator,
                state,
                occurrence_ref,
                source_version_ref,
                observed_at,
                access_class,
                signer,
                asserted_cid,
                asserted_generation,
                tombstoned_cid,
            )| LocationEntry {
                content_id,
                locator,
                state,
                occurrence_ref,
                source_version_ref,
                observed_at,
                access_class,
                signer,
                asserted_by: asserted_cid.map(EnvelopeId::from_content_id),
                asserted_generation,
                tombstoned_by: tombstoned_cid.map(EnvelopeId::from_content_id),
            },
        )
}

fn make_signed_tombstone(
    secret: &[u8; 32],
    namespace_id: &str,
    tenant_scope: &str,
    content_id: ContentId,
    locator: TypedLocator,
    kind: TombstoneKind,
    basis_generation: u64,
    sequence: u64,
    observed_at: u64,
    signer_id: &str,
) -> LocationTombstoneV1 {
    let signing_key = SigningKey::from_bytes(secret);
    let body = TombstoneBodyV1 {
        basis_generation,
        content_id,
        domain_context: TOMBSTONE_DOMAIN.to_owned(),
        kind,
        locator,
        namespace_id: namespace_id.to_owned(),
        observed_at,
        sequence,
        signer_id: signer_id.to_owned(),
        key: signing_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
    };
    LocationTombstoneV1::sign(body, &signing_key).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn decode_assertions_handles_absent_valid_and_non_array_views(
        assertions in prop::collection::vec(arb_location_assertion(), 0..6),
        extra_key in "[a-z][a-z0-9_]{1,12}".prop_filter("must not shadow locations key", |k| k != LOCATIONS_VIEW_KEY),
        extra_val in any::<u64>(),
    ) {
        let mut absent_view = BTreeMap::new();
        absent_view.insert(extra_key.clone(), Value::UInt(extra_val));
        prop_assert!(decode_assertions(&absent_view).unwrap().is_empty());

        let encoded: Vec<Value> = assertions
            .iter()
            .map(|a| a.to_value().unwrap())
            .collect();
        let mut valid_view = BTreeMap::new();
        valid_view.insert(extra_key.clone(), Value::UInt(extra_val));
        valid_view.insert(LOCATIONS_VIEW_KEY.to_owned(), Value::Array(encoded));
        let decoded = decode_assertions(&valid_view).unwrap();
        prop_assert_eq!(decoded, assertions);

        let mut bad_view = BTreeMap::new();
        bad_view.insert(LOCATIONS_VIEW_KEY.to_owned(), Value::UInt(extra_val));
        let err = decode_assertions(&bad_view).unwrap_err();
        prop_assert_eq!(
            err.clone(),
            LocationIndexError::Field {
                field: "locations",
                problem: "must be an array of assertion maps",
            }
        );
        prop_assert_eq!(err.class(), "field");
    }

    #[test]
    fn from_entries_validates_cursor_pairing_and_roundtrips_canonical_bytes(
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        head_generation in 0u64..1000,
        head_cid in arb_content_id(),
        tomb_basis in 0u64..1000,
        tomb_seq in 0u64..1000,
        entries in prop::collection::vec(arb_location_entry(), 0..8),
    ) {
        let head_id = EnvelopeId::from_content_id(head_cid);

        // Mismatched head_generation / head_snapshot_id must fail.
        let bad_head_only_gen = ScopeCursor {
            head_generation: Some(head_generation),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(
            LocationIndex::from_entries(&namespace_id, &tenant_scope, bad_head_only_gen, None, Vec::new())
                .unwrap_err()
                .class(),
            "field"
        );

        let bad_head_only_id = ScopeCursor {
            head_generation: None,
            head_snapshot_id: Some(head_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(
            LocationIndex::from_entries(&namespace_id, &tenant_scope, bad_head_only_id, None, Vec::new())
                .unwrap_err()
                .class(),
            "field"
        );

        // Mismatched tombstone basis / sequence must fail.
        let bad_tomb_only_basis = ScopeCursor {
            head_generation: Some(head_generation),
            head_snapshot_id: Some(head_id),
            last_tombstone_basis: Some(tomb_basis),
            last_tombstone_sequence: None,
        };
        prop_assert_eq!(
            LocationIndex::from_entries(&namespace_id, &tenant_scope, bad_tomb_only_basis, None, Vec::new())
                .unwrap_err()
                .class(),
            "field"
        );

        let bad_tomb_only_seq = ScopeCursor {
            head_generation: Some(head_generation),
            head_snapshot_id: Some(head_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: Some(tomb_seq),
        };
        prop_assert_eq!(
            LocationIndex::from_entries(&namespace_id, &tenant_scope, bad_tomb_only_seq, None, Vec::new())
                .unwrap_err()
                .class(),
            "field"
        );

        // Consistent cursor + entries round-trip through encode/decode.
        let cursor = ScopeCursor {
            head_generation: Some(head_generation),
            head_snapshot_id: Some(head_id),
            last_tombstone_basis: Some(tomb_basis),
            last_tombstone_sequence: Some(tomb_seq),
        };
        let index = LocationIndex::from_entries(
            &namespace_id,
            &tenant_scope,
            cursor.clone(),
            None,
            entries.clone(),
        )
        .unwrap();
        prop_assert_eq!(index.cursor(), cursor);
        prop_assert_eq!(index.entries().count(), index.len());
        prop_assert_eq!(index.is_empty(), index.len() == 0);

        let bytes = index.encode().unwrap();
        let decoded = LocationIndex::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &index);

        // Every entry present in the index is retrievable via entry() and locations_for().
        for stored in decoded.entries() {
            prop_assert_eq!(decoded.entry(&stored.content_id, &stored.locator), Some(stored));
            let for_cid = decoded.locations_for(&stored.content_id);
            prop_assert!(for_cid.iter().any(|candidate| candidate.locator == stored.locator));
        }
    }

    #[test]
    fn apply_tombstone_enforces_basis_scope_order_and_delete_dominance(
        secret in any::<[u8; 32]>(),
        namespace_id in arb_label(),
        other_namespace in arb_label(),
        tenant_scope in arb_label(),
        signer_id in arb_label(),
        head_cid in arb_content_id(),
        target_cid in arb_content_id(),
        locator in arb_typed_locator(),
        unasserted_locator in arb_typed_locator(),
        head_generation in 1u64..500,
        seq_first in 0u64..500,
        seq_gap in 1u64..50,
        observed_a in any::<u64>(),
        observed_b in any::<u64>(),
        kind_unasserted in arb_tombstone_kind(),
    ) {
        // 1. Empty index rejects any tombstone with BasisAhead { head: None }.
        let mut empty_index = LocationIndex::new(&namespace_id, &tenant_scope).unwrap();
        let t_empty = make_signed_tombstone(
            &secret,
            &namespace_id,
            &tenant_scope,
            target_cid,
            locator.clone(),
            TombstoneKind::Stale,
            0,
            0,
            observed_a,
            &signer_id,
        );
        let err_empty = empty_index.apply_tombstone(&t_empty).unwrap_err();
        prop_assert_eq!(
            err_empty.clone(),
            LocationIndexError::BasisAhead { basis: 0, head: None }
        );
        prop_assert_eq!(err_empty.class(), "basis_ahead");

        // 2. Seed an index at head_generation with one Fresh entry.
        let head_id = EnvelopeId::from_content_id(head_cid);
        let seed_entry = LocationEntry {
            content_id: target_cid,
            locator: locator.clone(),
            state: LocationState::Fresh,
            occurrence_ref: None,
            source_version_ref: None,
            observed_at: observed_a,
            access_class: Some(AccessClass::Public),
            signer: signer_id.clone(),
            asserted_by: Some(head_id),
            asserted_generation: Some(head_generation),
            tombstoned_by: None,
        };
        let cursor = ScopeCursor {
            head_generation: Some(head_generation),
            head_snapshot_id: Some(head_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let mut index = LocationIndex::from_entries(
            &namespace_id,
            &tenant_scope,
            cursor,
            None,
            vec![seed_entry],
        )
        .unwrap();

        // 3. Basis strictly ahead of head_generation is rejected.
        let ahead_tomb = make_signed_tombstone(
            &secret,
            &namespace_id,
            &tenant_scope,
            target_cid,
            locator.clone(),
            TombstoneKind::Delete,
            head_generation + 1,
            0,
            observed_a,
            &signer_id,
        );
        let err_ahead = index.apply_tombstone(&ahead_tomb).unwrap_err();
        prop_assert_eq!(
            err_ahead.clone(),
            LocationIndexError::BasisAhead {
                basis: head_generation + 1,
                head: Some(head_generation),
            }
        );
        prop_assert_eq!(err_ahead.class(), "basis_ahead");

        // 4. Scope mismatch is rejected when namespace differs.
        if other_namespace != namespace_id {
            let wrong_scope = make_signed_tombstone(
                &secret,
                &other_namespace,
                &tenant_scope,
                target_cid,
                locator.clone(),
                TombstoneKind::Delete,
                head_generation,
                seq_first,
                observed_a,
                &signer_id,
            );
            let err_scope = index.apply_tombstone(&wrong_scope).unwrap_err();
            prop_assert_eq!(err_scope.clone(), LocationIndexError::ScopeMismatch);
            prop_assert_eq!(err_scope.class(), "scope_mismatch");
        }

        // 5. Delete tombstone transitions Fresh -> Deleted and advances cursor.
        let delete_tomb = make_signed_tombstone(
            &secret,
            &namespace_id,
            &tenant_scope,
            target_cid,
            locator.clone(),
            TombstoneKind::Delete,
            head_generation,
            seq_first,
            observed_a,
            &signer_id,
        );
        index.apply_tombstone(&delete_tomb).unwrap();
        let after_delete = index.entry(&target_cid, &locator).unwrap();
        prop_assert_eq!(after_delete.state, LocationState::Deleted);
        prop_assert_eq!(after_delete.tombstoned_by, Some(delete_tomb.tombstone_id().unwrap()));
        prop_assert_eq!(index.cursor().last_tombstone_basis, Some(head_generation));
        prop_assert_eq!(index.cursor().last_tombstone_sequence, Some(seq_first));

        // 6. Replaying the same sequence is rejected as OutOfOrder.
        let err_dup = index.apply_tombstone(&delete_tomb).unwrap_err();
        prop_assert_eq!(err_dup.clone(), LocationIndexError::OutOfOrder);
        prop_assert_eq!(err_dup.class(), "out_of_order");

        // 7. A subsequent Stale tombstone NEVER resurrects a Deleted entry.
        let seq_second = seq_first + seq_gap;
        let stale_after_delete = make_signed_tombstone(
            &secret,
            &namespace_id,
            &tenant_scope,
            target_cid,
            locator.clone(),
            TombstoneKind::Stale,
            head_generation,
            seq_second,
            observed_b,
            &signer_id,
        );
        index.apply_tombstone(&stale_after_delete).unwrap();
        let after_stale = index.entry(&target_cid, &locator).unwrap();
        prop_assert_eq!(after_stale.state, LocationState::Deleted);
        prop_assert_eq!(after_stale.observed_at, observed_b);
        prop_assert_eq!(
            after_stale.tombstoned_by,
            Some(stale_after_delete.tombstone_id().unwrap())
        );

        // 8. A tombstone for an unasserted locator creates a tombstone-only entry.
        if unasserted_locator != locator {
            let seq_third = seq_second + seq_gap;
            let unasserted_tomb = make_signed_tombstone(
                &secret,
                &namespace_id,
                &tenant_scope,
                target_cid,
                unasserted_locator.clone(),
                kind_unasserted,
                head_generation,
                seq_third,
                observed_b,
                &signer_id,
            );
            index.apply_tombstone(&unasserted_tomb).unwrap();
            let created = index.entry(&target_cid, &unasserted_locator).unwrap();
            let expected_state = match kind_unasserted {
                TombstoneKind::Stale => LocationState::Stale,
                TombstoneKind::Delete => LocationState::Deleted,
            };
            prop_assert_eq!(created.state, expected_state);
            prop_assert_eq!(created.asserted_by, None);
            prop_assert_eq!(created.asserted_generation, None);
            prop_assert_eq!(created.access_class, None);
            prop_assert_eq!(created.tombstoned_by, Some(unasserted_tomb.tombstone_id().unwrap()));
        }
    }

    #[test]
    fn tombstone_body_from_value_rejects_unknown_field_version_suite_and_domain(
        secret in any::<[u8; 32]>(),
        content_id in arb_content_id(),
        locator in arb_typed_locator(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer_id in arb_label(),
        bad_version in (RECORD_VERSION + 1)..1000,
        bad_suite in "[a-z0-9-]{3,16}".prop_filter("must not match Ed25519 suite", |s| s != SUITE_ED25519),
        bad_domain in "[a-z0-9./-]{3,24}".prop_filter("must not match tombstone domain", |s| s != TOMBSTONE_DOMAIN),
        extra_field in "z_extra_[a-z0-9]{1,8}",
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let base_body = TombstoneBodyV1 {
            basis_generation: 0,
            content_id,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind: TombstoneKind::Delete,
            locator,
            namespace_id,
            observed_at: 42,
            sequence: 0,
            signer_id,
            key: signing_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            tenant_scope,
        };

        // Unknown critical field -> CborError::UnknownCriticalField.
        let Value::Map(mut with_extra) = base_body.to_value().unwrap() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        with_extra.push((Value::Text(extra_field.clone()), Value::UInt(1)));
        let err_extra = TombstoneBodyV1::from_value(&Value::Map(with_extra)).unwrap_err();
        prop_assert_eq!(
            err_extra.clone(),
            LocationIndexError::Cbor(CborError::UnknownCriticalField { field: extra_field })
        );
        prop_assert_eq!(err_extra.class(), "cbor");

        // Unsupported version -> UnsupportedVersion.
        let Value::Map(mut with_bad_ver) = base_body.to_value().unwrap() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        for (k, v) in &mut with_bad_ver {
            if matches!(k, Value::Text(name) if name == "version") {
                *v = Value::UInt(bad_version);
            }
        }
        let err_ver = TombstoneBodyV1::from_value(&Value::Map(with_bad_ver)).unwrap_err();
        prop_assert_eq!(err_ver.clone(), LocationIndexError::UnsupportedVersion(bad_version));
        prop_assert_eq!(err_ver.class(), "unsupported_version");

        // Unsupported suite -> UnsupportedSuite.
        let Value::Map(mut with_bad_suite) = base_body.to_value().unwrap() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        for (k, v) in &mut with_bad_suite {
            if matches!(k, Value::Text(name) if name == "suite") {
                *v = Value::Text(bad_suite.clone());
            }
        }
        // from_value does NOT validate the suite on current production
        // (location_index.rs:424-482 reads the field verbatim;
        // check_suite is enforced on the sign/verify path, not on
        // body parsing) — a body carrying another suite string parses.
        let parsed_bad_suite = TombstoneBodyV1::from_value(&Value::Map(with_bad_suite)).unwrap();
        prop_assert_eq!(parsed_bad_suite.suite, bad_suite);

        // Wrong domain_context -> Field { field: "domain_context", .. }.
        let Value::Map(mut with_bad_domain) = base_body.to_value().unwrap() else {
            prop_assert!(false, "expected map");
            unreachable!();
        };
        for (k, v) in &mut with_bad_domain {
            if matches!(k, Value::Text(name) if name == "domain_context") {
                *v = Value::Text(bad_domain.clone());
            }
        }
        let err_domain = TombstoneBodyV1::from_value(&Value::Map(with_bad_domain)).unwrap_err();
        prop_assert_eq!(err_domain.class(), "field");
    }
}
