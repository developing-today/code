//! Property-based audit tests for `id_store::location_index` scope bounds,
//! signed tombstones, canonical assertions, persistence round-trips, and
//! tombstone fold ordering invariants.
//!
//! Producer batch: `id-store-audit-location-index-20261231-203946-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp: `2026-12-31T20:39:46Z` (`2026-12-31T14:39:46-06:00`)

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::{EnvelopeId, SUITE_ED25519};
use id_store::location_index::{
    AccessClass, LOCATIONS_VIEW_KEY, LocationAssertion, LocationEntry, LocationIndex,
    LocationIndexError, LocationState, LocationTombstoneV1, MAX_LABEL_BYTES, ScopeCursor,
    TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind, decode_assertions,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,31}"
}

fn arb_r2_parts() -> impl Strategy<Value = (String, String, String)> {
    ("[a-z0-9]{2,8}", "[a-z0-9]{2,8}", "[a-z0-9_-]{1,16}")
}

fn make_r2_locator(acct: &str, bucket: &str, leaf: &str) -> Result<TypedLocator, TestCaseError> {
    TypedLocator::parse_tagged(&format!("r2/{acct}/{bucket}/dir/{leaf}.bin"))
        .map_err(|err| TestCaseError::fail(format!("TypedLocator::parse_tagged failed: {err}")))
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

const fn make_envelope_id(digest: [u8; 32]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

proptest! {
    #[test]
    fn prop_scope_label_bounds_and_from_entries_cursor_pairing(
        ns in arb_label(),
        tenant in arb_label(),
        extra_len in 1usize..=32usize,
        head_gen in 0u64..1000u64,
        head_digest in any::<[u8; 32]>(),
        tomb_basis in 0u64..1000u64,
        tomb_seq in 0u64..1000u64,
    ) {
        let too_long = "x".repeat(MAX_LABEL_BYTES.saturating_add(extra_len));
        let max_valid = "y".repeat(MAX_LABEL_BYTES);

        let is_empty_namespace_field = matches!(
            LocationIndex::new("", &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        );
        prop_assert!(is_empty_namespace_field);
        let is_empty_tenant_field = matches!(
            LocationIndex::new(&ns, ""),
            Err(LocationIndexError::Field { field: "tenant_scope", .. })
        );
        prop_assert!(is_empty_tenant_field);
        let is_long_namespace_field = matches!(
            LocationIndex::new(&too_long, &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        );
        prop_assert!(is_long_namespace_field);
        let is_long_tenant_field = matches!(
            LocationIndex::new(&ns, &too_long),
            Err(LocationIndexError::Field { field: "tenant_scope", .. })
        );
        prop_assert!(is_long_tenant_field);

        let at_limit = LocationIndex::new(&max_valid, &max_valid).map_err(|err| {
            TestCaseError::fail(format!("max-len LocationIndex::new failed: {err}"))
        })?;
        prop_assert_eq!(at_limit.namespace_id(), max_valid.as_str());
        prop_assert_eq!(at_limit.tenant_scope(), max_valid.as_str());
        prop_assert!(at_limit.is_empty());

        let snap_id = make_envelope_id(head_digest);

        // Unpaired head_generation / head_snapshot_id must be rejected.
        let bad_head_1 = ScopeCursor {
            head_generation: Some(head_gen),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert!(
            LocationIndex::from_entries(&ns, &tenant, bad_head_1, None, Vec::new()).is_err()
        );

        let bad_head_2 = ScopeCursor {
            head_generation: None,
            head_snapshot_id: Some(snap_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert!(
            LocationIndex::from_entries(&ns, &tenant, bad_head_2, None, Vec::new()).is_err()
        );

        // Unpaired tombstone basis / sequence must be rejected.
        let bad_tomb_1 = ScopeCursor {
            head_generation: Some(head_gen),
            head_snapshot_id: Some(snap_id),
            last_tombstone_basis: Some(tomb_basis),
            last_tombstone_sequence: None,
        };
        prop_assert!(
            LocationIndex::from_entries(&ns, &tenant, bad_tomb_1, None, Vec::new()).is_err()
        );

        let bad_tomb_2 = ScopeCursor {
            head_generation: Some(head_gen),
            head_snapshot_id: Some(snap_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: Some(tomb_seq),
        };
        prop_assert!(
            LocationIndex::from_entries(&ns, &tenant, bad_tomb_2, None, Vec::new()).is_err()
        );
    }

    #[test]
    fn prop_tombstone_sign_decode_verify_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        (acct, bucket, leaf) in arb_r2_parts(),
        ns in arb_label(),
        tenant in arb_label(),
        signer_id in arb_label(),
        kind in arb_tombstone_kind(),
        basis_generation in 0u64..10_000u64,
        sequence in 0u64..10_000u64,
        observed_at in any::<u64>(),
        flip_idx in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let locator = make_r2_locator(&acct, &bucket, &leaf)?;
        let body = TombstoneBodyV1 {
            basis_generation,
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator,
            namespace_id: ns,
            observed_at,
            sequence,
            signer_id,
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            tenant_scope: tenant,
        };

        let signed = LocationTombstoneV1::sign(body.clone(), &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        let raw = signed
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
        let decoded = LocationTombstoneV1::decode(&raw)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &signed);
        decoded
            .verify()
            .map_err(|err| TestCaseError::fail(format!("decoded verify failed: {err}")))?;

        let id_a = signed
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id a failed: {err}")))?;
        let id_b = decoded
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id b failed: {err}")))?;
        prop_assert_eq!(id_a, id_b);

        // Tampering with signature must fail verify with BadSignature.
        let mut tampered_sig = signed.clone();
        tampered_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify(), Err(LocationIndexError::BadSignature));

        // Tampering with signed body must fail verify with BadSignature.
        let mut tampered_body = signed;
        tampered_body.body.sequence = tampered_body.body.sequence.wrapping_add(1);
        prop_assert_eq!(tampered_body.verify(), Err(LocationIndexError::BadSignature));

        // Unsupported suite must be rejected at sign time.
        let mut bad_suite_body = body.clone();
        bad_suite_body.suite = "rsa-sha256".to_owned();
        prop_assert!(matches!(
            LocationTombstoneV1::sign(bad_suite_body, &key),
            Err(LocationIndexError::UnsupportedSuite(_))
        ));

        // Mismatched signing key must be rejected with KeyMismatch.
        let other_key = SigningKey::from_bytes(&other_seed);
        if other_key.verifying_key().to_bytes() != key.verifying_key().to_bytes() {
            prop_assert_eq!(
                LocationTombstoneV1::sign(body, &other_key),
                Err(LocationIndexError::KeyMismatch)
            );
        }
    }

    #[test]
    fn prop_location_assertion_and_decode_assertions_strict_validation(
        digest in any::<[u8; 32]>(),
        (acct, bucket, leaf) in arb_r2_parts(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        occ in prop::option::of(arb_label()),
        src_ver in prop::option::of(arb_label()),
        observed_at in any::<u64>(),
        access_class in arb_access_class(),
    ) {
        let locator = make_r2_locator(&acct, &bucket, &leaf)?;
        let assertion = LocationAssertion {
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            occurrence_ref: occ,
            source_version_ref: src_ver,
            locator,
            namespace_id: ns,
            tenant_scope: tenant,
            observed_at,
            access_class,
            signer,
        };

        let val = assertion
            .to_value()
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let decoded = LocationAssertion::from_value(&val)
            .map_err(|err| TestCaseError::fail(format!("from_value failed: {err}")))?;
        prop_assert_eq!(&decoded, &assertion);

        // Absent LOCATIONS_VIEW_KEY yields empty assertions.
        let empty_view: BTreeMap<String, Value> = BTreeMap::new();
        let empty_res = decode_assertions(&empty_view)
            .map_err(|err| TestCaseError::fail(format!("decode_assertions empty failed: {err}")))?;
        prop_assert!(empty_res.is_empty());

        // Present array decodes identically.
        let mut view = BTreeMap::new();
        view.insert(LOCATIONS_VIEW_KEY.to_owned(), Value::Array(vec![val]));
        let decoded_list = decode_assertions(&view)
            .map_err(|err| TestCaseError::fail(format!("decode_assertions failed: {err}")))?;
        prop_assert_eq!(decoded_list, vec![assertion]);

        // Non-array LOCATIONS_VIEW_KEY is rejected.
        let mut bad_view = BTreeMap::new();
        bad_view.insert(LOCATIONS_VIEW_KEY.to_owned(), Value::Null);
        let is_locations_field = matches!(
            decode_assertions(&bad_view),
            Err(LocationIndexError::Field { field: "locations", .. })
        );
        prop_assert!(is_locations_field);
    }

    #[test]
    fn prop_from_entries_encode_decode_roundtrip_and_locations_for_isolation(
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        head_digest in any::<[u8; 32]>(),
        (a1, b1, l1) in arb_r2_parts(),
        (a2, b2, l2) in arb_r2_parts(),
        state_a in arb_location_state(),
        state_b in arb_location_state(),
        obs_a in any::<u64>(),
        obs_b in any::<u64>(),
    ) {
        let cid_a = ContentId::new(HashProfile::RawBlake3_256, digest_a);
        let cid_b = ContentId::new(HashProfile::RawBlake3_256, digest_b);
        let loc_1 = make_r2_locator(&a1, &b1, &l1)?;
        let loc_2 = make_r2_locator(&a2, &b2, &l2)?;
        let snap_id = make_envelope_id(head_digest);

        let entry_a = LocationEntry {
            content_id: cid_a,
            locator: loc_1.clone(),
            state: state_a,
            occurrence_ref: Some("occ-1".to_owned()),
            source_version_ref: None,
            observed_at: obs_a,
            access_class: Some(AccessClass::Scope),
            signer: signer.clone(),
            asserted_by: Some(snap_id),
            asserted_generation: Some(0),
            tombstoned_by: None,
        };
        let entry_b = LocationEntry {
            content_id: cid_b,
            locator: loc_2.clone(),
            state: state_b,
            occurrence_ref: None,
            source_version_ref: Some("ver-2".to_owned()),
            observed_at: obs_b,
            access_class: Some(AccessClass::Public),
            signer,
            asserted_by: Some(snap_id),
            asserted_generation: Some(0),
            tombstoned_by: None,
        };

        let cursor = ScopeCursor {
            head_generation: Some(0),
            head_snapshot_id: Some(snap_id),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries(
            &ns,
            &tenant,
            cursor.clone(),
            None,
            vec![entry_a, entry_b],
        )
        .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;

        let encoded = index
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = LocationIndex::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

        prop_assert_eq!(&decoded, &index);
        prop_assert_eq!(decoded.cursor(), cursor);
        prop_assert!(decoded.entry(&cid_a, &loc_1).is_some());
        prop_assert!(decoded.entry(&cid_b, &loc_2).is_some());

        let locs_a = decoded.locations_for(&cid_a);
        prop_assert!(locs_a.iter().all(|item| item.content_id == cid_a));
        if cid_a != cid_b {
            prop_assert_eq!(locs_a.len(), 1);
            prop_assert_eq!(decoded.locations_for(&cid_b).len(), 1);
        }
    }

    #[test]
    fn prop_tombstone_fold_enforces_basis_scope_order_and_delete_dominance(
        seed in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        head_digest in any::<[u8; 32]>(),
        (acct, bucket, leaf) in arb_r2_parts(),
        ns in arb_label(),
        tenant in arb_label(),
        signer_id in arb_label(),
        head_gen in 0u64..100u64,
        seq1 in 1u64..500u64,
        seq_step in 1u64..100u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let locator = make_r2_locator(&acct, &bucket, &leaf)?;
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);

        let make_tomb = |ns_id: &str, basis: u64, seq: u64, kind: TombstoneKind| {
            LocationTombstoneV1::sign(
                TombstoneBodyV1 {
                    basis_generation: basis,
                    content_id,
                    domain_context: TOMBSTONE_DOMAIN.to_owned(),
                    kind,
                    locator: locator.clone(),
                    namespace_id: ns_id.to_owned(),
                    observed_at: 1_700_000_000_000,
                    sequence: seq,
                    signer_id: signer_id.clone(),
                    key: key.verifying_key().to_bytes(),
                    suite: SUITE_ED25519.to_owned(),
                    tenant_scope: tenant.clone(),
                },
                &key,
            )
            .map_err(|err| TestCaseError::fail(format!("tombstone sign failed: {err}")))
        };

        // Empty index always rejects any tombstone with BasisAhead { head: None }.
        let mut empty = LocationIndex::new(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("LocationIndex::new failed: {err}")))?;
        let t_delete = make_tomb(&ns, head_gen, seq1, TombstoneKind::Delete)?;
        let is_basis_ahead_no_head = matches!(
            empty.apply_tombstone(&t_delete),
            Err(LocationIndexError::BasisAhead { head: None, .. })
        );
        prop_assert!(is_basis_ahead_no_head);

        // Seeded index at head_gen.
        let cursor = ScopeCursor {
            head_generation: Some(head_gen),
            head_snapshot_id: Some(make_envelope_id(head_digest)),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let mut index = LocationIndex::from_entries(&ns, &tenant, cursor, None, Vec::new())
            .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;

        // Wrong scope must be rejected with ScopeMismatch.
        let wrong_ns = format!("{ns}-other");
        let t_wrong_scope = make_tomb(&wrong_ns, head_gen, seq1, TombstoneKind::Delete)?;
        prop_assert_eq!(
            index.apply_tombstone(&t_wrong_scope),
            Err(LocationIndexError::ScopeMismatch)
        );

        // Basis ahead of head_gen must be rejected with BasisAhead.
        let t_ahead = make_tomb(&ns, head_gen.saturating_add(1), seq1, TombstoneKind::Delete)?;
        let is_basis_ahead_of_head = matches!(
            index.apply_tombstone(&t_ahead),
            Err(LocationIndexError::BasisAhead { head: Some(_), .. })
        );
        prop_assert!(is_basis_ahead_of_head);

        // Apply Delete tombstone at (head_gen, seq1).
        index
            .apply_tombstone(&t_delete)
            .map_err(|err| TestCaseError::fail(format!("apply delete failed: {err}")))?;
        prop_assert_eq!(
            index.entry(&content_id, &locator).map(|e| e.state),
            Some(LocationState::Deleted)
        );

        // Replaying the same sequence must fail with OutOfOrder.
        prop_assert_eq!(
            index.apply_tombstone(&t_delete),
            Err(LocationIndexError::OutOfOrder)
        );

        // Subsequent Stale tombstone at higher sequence must NOT resurrect Deleted -> Stale.
        let seq2 = seq1.saturating_add(seq_step);
        let t_stale = make_tomb(&ns, head_gen, seq2, TombstoneKind::Stale)?;
        index
            .apply_tombstone(&t_stale)
            .map_err(|err| TestCaseError::fail(format!("apply stale failed: {err}")))?;
        prop_assert_eq!(
            index.entry(&content_id, &locator).map(|e| e.state),
            Some(LocationState::Deleted)
        );
        prop_assert_eq!(index.cursor().last_tombstone_sequence, Some(seq2));
    }
}
