//! Cross-module property-based tests for `id_store::location_index` and
//! `id_store::location_policy` (Refs #4405).
//!
//! Exercises token round-trips and scope-label bounds, `LocationAssertion` and
//! Ed25519-signed `LocationTombstoneV1` canonical CBOR round-trips and tamper
//! rejection, `LocationIndex` CBOR persistence and cursor validation, the full
//! `ScopeAuthorization` privacy visibility matrix with zero count leakage,
//! internal vs. coalesced external existence acknowledgements, and tombstone
//! state transitions (delete dominating stale, out-of-order rejection).

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::{EnvelopeId, SUITE_ED25519};
use id_store::location_index::{
    AccessClass, LocationAssertion, LocationEntry, LocationIndex, LocationIndexError,
    LocationState, LocationTombstoneV1, MAX_LABEL_BYTES, ScopeCursor, TOMBSTONE_DOMAIN,
    TombstoneBodyV1, TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn make_locator(kind_idx: u8, stem: &str) -> Result<TypedLocator, TestCaseError> {
    let tagged = match kind_idx % 3 {
        0 => format!("r2/acct/bucket/{stem}"),
        1 => format!("laptop/host-1/home/user/{stem}"),
        _ => format!("drive/acct/{stem}/https://drive.example/{stem}"),
    };
    TypedLocator::parse_tagged(&tagged)
        .map_err(|err| TestCaseError::fail(format!("parse_tagged({tagged}): {err}")))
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

fn make_entry(
    content_id: ContentId,
    locator: TypedLocator,
    state: LocationState,
    access_class: Option<AccessClass>,
    observed_at: u64,
) -> LocationEntry {
    LocationEntry {
        content_id,
        locator,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        observed_at,
        access_class,
        signer: String::from("harvester"),
        asserted_by: None,
        asserted_generation: Some(1),
        tombstoned_by: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_token_roundtrips_and_scope_authorization_label_bounds(
        ac in arb_access_class(),
        st in arb_location_state(),
        tk in arb_tombstone_kind(),
        ns in "[a-z0-9/_-]{1,24}",
        tenant in "[a-z0-9/_-]{1,24}",
        unknown in "unknown_[a-z]{1,12}",
    ) {
        prop_assert_eq!(AccessClass::from_token(ac.token()), Ok(ac));
        prop_assert_eq!(LocationState::from_token(st.token()), Ok(st));
        prop_assert_eq!(TombstoneKind::from_token(tk.token()), Ok(tk));

        prop_assert!(AccessClass::from_token(&unknown).is_err());
        prop_assert!(LocationState::from_token(&unknown).is_err());
        prop_assert!(TombstoneKind::from_token(&unknown).is_err());

        let auth = ScopeAuthorization::for_scope(ns.clone(), tenant.clone())
            .map_err(|err| TestCaseError::fail(format!("for_scope: {err}")))?;
        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert!(!auth.public_visible());
        prop_assert!(auth.unverified_visible());

        let anon = ScopeAuthorization::anonymous();
        prop_assert_eq!(anon.namespace_id(), "");
        prop_assert_eq!(anon.tenant_scope(), "");
        prop_assert!(!anon.public_visible());
        prop_assert!(!anon.unverified_visible());

        // Empty and > MAX_LABEL_BYTES labels must be rejected.
        prop_assert!(ScopeAuthorization::for_scope("", tenant.clone()).is_err());
        prop_assert!(ScopeAuthorization::for_scope(ns.clone(), "").is_err());
        let too_long = "x".repeat(MAX_LABEL_BYTES + 1);
        prop_assert!(ScopeAuthorization::for_scope(too_long.clone(), tenant).is_err());
        prop_assert!(ScopeAuthorization::for_scope(ns, too_long).is_err());
    }

    #[test]
    fn prop_location_assertion_and_tombstone_canonical_roundtrip_and_sig_tamper(
        seed in prop::array::uniform32(any::<u8>()),
        digest in prop::array::uniform32(any::<u8>()),
        kind_idx in 0u8..3u8,
        stem in "[a-z0-9-]{3,12}",
        ac in arb_access_class(),
        tk in arb_tombstone_kind(),
        observed_at in any::<u64>(),
        basis_generation in 1u64..1000u64,
        sequence in 1u64..1000u64,
        with_refs in any::<bool>(),
    ) {
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let locator = make_locator(kind_idx, &stem)?;

        let assertion = LocationAssertion {
            content_id,
            occurrence_ref: if with_refs {
                Some(String::from("occ-1"))
            } else {
                None
            },
            source_version_ref: if with_refs {
                Some(String::from("ver-1"))
            } else {
                None
            },
            locator: locator.clone(),
            namespace_id: String::from("ns/alpha"),
            tenant_scope: String::from("tenant/a"),
            observed_at,
            access_class: ac,
            signer: String::from("sidecar-writer"),
        };
        let val = assertion
            .to_value()
            .map_err(|err| TestCaseError::fail(format!("assertion to_value: {err}")))?;
        let decoded_assertion = LocationAssertion::from_value(&val)
            .map_err(|err| TestCaseError::fail(format!("assertion from_value: {err}")))?;
        prop_assert_eq!(decoded_assertion, assertion);

        let signing_key = SigningKey::from_bytes(&seed);
        let body = TombstoneBodyV1 {
            basis_generation,
            content_id,
            domain_context: String::from(TOMBSTONE_DOMAIN),
            kind: tk,
            locator,
            namespace_id: String::from("ns/alpha"),
            observed_at,
            sequence,
            signer_id: String::from("tombstone-writer"),
            key: signing_key.verifying_key().to_bytes(),
            suite: String::from(SUITE_ED25519),
            tenant_scope: String::from("tenant/a"),
        };
        let mut tomb = LocationTombstoneV1::sign(body, &signing_key)
            .map_err(|err| TestCaseError::fail(format!("tombstone sign: {err}")))?;
        prop_assert!(tomb.verify().is_ok());

        let bytes = tomb
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("tombstone canonical_bytes: {err}")))?;
        let decoded_tomb = LocationTombstoneV1::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("tombstone decode: {err}")))?;
        prop_assert_eq!(&decoded_tomb, &tomb);
        prop_assert!(decoded_tomb.verify().is_ok());

        // Flipping a signature byte must invalidate verification.
        tomb.signature[0] ^= 0xFF;
        prop_assert!(tomb.verify().is_err());
    }

    #[test]
    fn prop_location_index_cbor_encode_decode_roundtrip_and_cursor_validation(
        digest in prop::array::uniform32(any::<u8>()),
        stem in "[a-z0-9-]{3,10}",
        observed_at in any::<u64>(),
    ) {
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let loc_pub = make_locator(0, &format!("pub-{stem}"))?;
        let loc_scope = make_locator(1, &format!("scp-{stem}"))?;
        let entries = vec![
            make_entry(content_id, loc_pub, LocationState::Fresh, Some(AccessClass::Public), observed_at),
            make_entry(content_id, loc_scope, LocationState::Fresh, Some(AccessClass::Scope), observed_at),
        ];

        let cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries("ns/main", "tenant/t1", cursor, None, entries)
            .map_err(|err| TestCaseError::fail(format!("from_entries: {err}")))?;

        let encoded = index
            .encode()
            .map_err(|err| TestCaseError::fail(format!("index encode: {err}")))?;
        let decoded = LocationIndex::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("index decode: {err}")))?;
        prop_assert_eq!(decoded, index);

        // Mismatched cursor fields must be rejected.
        let bad_head = ScopeCursor {
            head_generation: Some(1),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert!(LocationIndex::from_entries("ns/main", "tenant/t1", bad_head, None, Vec::new()).is_err());

        let bad_tomb = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: Some(1),
            last_tombstone_sequence: None,
        };
        prop_assert!(LocationIndex::from_entries("ns/main", "tenant/t1", bad_tomb, None, Vec::new()).is_err());
    }

    #[test]
    fn prop_privacy_visibility_matrix_and_no_count_leakage(
        digest in prop::array::uniform32(any::<u8>()),
        stem in "[a-z0-9]{3,8}",
        extra_scope_entries in 0usize..5usize,
    ) {
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let loc_pub = make_locator(0, &format!("p-{stem}"))?;
        let loc_scope = make_locator(1, &format!("s-{stem}"))?;
        let loc_unv = make_locator(2, &format!("u-{stem}"))?;
        let loc_tomb = make_locator(0, &format!("t-{stem}"))?;

        let mut entries = vec![
            make_entry(content_id, loc_pub.clone(), LocationState::Fresh, Some(AccessClass::Public), 10),
            make_entry(content_id, loc_scope.clone(), LocationState::Fresh, Some(AccessClass::Scope), 11),
            make_entry(content_id, loc_unv.clone(), LocationState::Unverified, Some(AccessClass::StoredUnverified), 12),
            make_entry(content_id, loc_tomb.clone(), LocationState::Deleted, None, 13),
        ];
        for i in 0..extra_scope_entries {
            let extra_loc = make_locator(1, &format!("extra-{i}-{stem}"))?;
            entries.push(make_entry(content_id, extra_loc, LocationState::Fresh, Some(AccessClass::Scope), 20));
        }

        let empty_cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries("ns/alpha", "tenant/a", empty_cursor, None, entries)
            .map_err(|err| TestCaseError::fail(format!("from_entries: {err}")))?;

        // 1. Anonymous with no grants sees nothing regardless of extra_scope_entries.
        let anon = ScopeAuthorization::anonymous();
        let anon_view = anon.view(&index);
        prop_assert!(anon_view.is_visibly_empty());
        prop_assert_eq!(anon_view.visible_len(), 0);
        prop_assert_eq!(anon_view.candidate_count(&content_id), 0);
        prop_assert!(anon_view.projection().is_empty());

        // 2. Anonymous with public grant sees ONLY the 1 Public entry (never leaks scope/unverified/tombstone count).
        let pub_reader = ScopeAuthorization::anonymous().with_public_visible(true);
        let pub_view = pub_reader.view(&index);
        prop_assert_eq!(pub_view.visible_len(), 1);
        prop_assert_eq!(pub_view.candidate_count(&content_id), 1);
        prop_assert!(pub_view.entry(&content_id, &loc_pub).is_some());
        prop_assert!(pub_view.entry(&content_id, &loc_scope).is_none());
        prop_assert!(pub_view.entry(&content_id, &loc_unv).is_none());
        prop_assert!(pub_view.entry(&content_id, &loc_tomb).is_none());

        // 3. Different scope without public grant sees nothing.
        let other_scope = ScopeAuthorization::for_scope("ns/beta", "tenant/a")
            .map_err(|err| TestCaseError::fail(format!("other_scope: {err}")))?;
        prop_assert_eq!(other_scope.view(&index).visible_len(), 0);

        // 4. Own scope without unverified grant hides StoredUnverified only.
        let own_no_unv = ScopeAuthorization::for_scope("ns/alpha", "tenant/a")
            .map_err(|err| TestCaseError::fail(format!("own_no_unv: {err}")))?
            .with_unverified_visible(false);
        let own_no_unv_view = own_no_unv.view(&index);
        prop_assert_eq!(own_no_unv_view.visible_len(), 3 + extra_scope_entries);
        prop_assert!(own_no_unv_view.entry(&content_id, &loc_unv).is_none());
        prop_assert!(own_no_unv_view.entry(&content_id, &loc_tomb).is_some());

        // 5. Own scope with default grants sees all entries in the index.
        let own_full = ScopeAuthorization::for_scope("ns/alpha", "tenant/a")
            .map_err(|err| TestCaseError::fail(format!("own_full: {err}")))?;
        let own_full_view = own_full.view(&index);
        prop_assert_eq!(own_full_view.visible_len(), 4 + extra_scope_entries);
        prop_assert_eq!(own_full_view.projection().len(), 4 + extra_scope_entries);
    }

    #[test]
    fn prop_acknowledgements_internal_and_external_coalescing(
        digest in prop::array::uniform32(any::<u8>()),
        stem in "[a-z0-9]{3,8}",
    ) {
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let loc_fresh = make_locator(0, &format!("f-{stem}"))?;
        let loc_unv = make_locator(1, &format!("u-{stem}"))?;
        let loc_stale = make_locator(2, &format!("s-{stem}"))?;
        let loc_del = make_locator(0, &format!("d-{stem}"))?;
        let loc_absent = make_locator(1, &format!("a-{stem}"))?;

        let entries = vec![
            make_entry(content_id, loc_fresh.clone(), LocationState::Fresh, Some(AccessClass::Scope), 1),
            make_entry(content_id, loc_unv.clone(), LocationState::Unverified, Some(AccessClass::StoredUnverified), 2),
            make_entry(content_id, loc_stale.clone(), LocationState::Stale, Some(AccessClass::Scope), 3),
            make_entry(content_id, loc_del.clone(), LocationState::Deleted, Some(AccessClass::Scope), 4),
        ];
        let cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries("ns/ack", "tenant/ack", cursor, None, entries)
            .map_err(|err| TestCaseError::fail(format!("from_entries: {err}")))?;

        let own = ScopeAuthorization::for_scope("ns/ack", "tenant/ack")
            .map_err(|err| TestCaseError::fail(format!("own: {err}")))?;
        let own_view = own.view(&index);

        prop_assert_eq!(own_view.acknowledge(&content_id, &loc_fresh), AckResult::VerifiedPresent);
        prop_assert_eq!(own_view.acknowledge_external(&content_id, &loc_fresh), ExternalAck::VerifiedPresent);

        prop_assert_eq!(own_view.acknowledge(&content_id, &loc_unv), AckResult::Indeterminate);
        prop_assert_eq!(own_view.acknowledge_external(&content_id, &loc_unv), ExternalAck::NotVerifiedPresent);

        for loc in [&loc_stale, &loc_del, &loc_absent] {
            prop_assert_eq!(own_view.acknowledge(&content_id, loc), AckResult::NotPresent);
            prop_assert_eq!(own_view.acknowledge_external(&content_id, loc), ExternalAck::NotVerifiedPresent);
        }

        // Unauthorized caller receives NotPresent / NotVerifiedPresent even for the Fresh entry.
        let anon = ScopeAuthorization::anonymous();
        let anon_view = anon.view(&index);
        prop_assert_eq!(anon_view.acknowledge(&content_id, &loc_fresh), AckResult::NotPresent);
        prop_assert_eq!(anon_view.acknowledge_external(&content_id, &loc_fresh), ExternalAck::NotVerifiedPresent);
    }

    #[test]
    fn prop_tombstone_apply_delete_dominates_stale_and_policy_reflects_transition(
        seed in prop::array::uniform32(any::<u8>()),
        digest in prop::array::uniform32(any::<u8>()),
        snap_digest in prop::array::uniform32(any::<u8>()),
        stem in "[a-z0-9]{3,8}",
    ) {
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let loc = make_locator(0, &format!("tomb-{stem}"))?;
        let snap_id = ContentId::new(HashProfile::RawBlake3_256, snap_digest);

        let cursor = ScopeCursor {
            head_generation: Some(1),
            head_snapshot_id: Some(EnvelopeId::from_content_id(snap_id)),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let entry = make_entry(content_id, loc.clone(), LocationState::Fresh, Some(AccessClass::Public), 100);
        let mut index = LocationIndex::from_entries("ns/tomb", "tenant/tomb", cursor, None, vec![entry])
            .map_err(|err| TestCaseError::fail(format!("from_entries: {err}")))?;

        let signing_key = SigningKey::from_bytes(&seed);
        let pub_auth = ScopeAuthorization::anonymous().with_public_visible(true);
        prop_assert_eq!(pub_auth.view(&index).acknowledge(&content_id, &loc), AckResult::VerifiedPresent);

        let make_tomb = |kind: TombstoneKind, sequence: u64, observed_at: u64| {
            LocationTombstoneV1::sign(
                TombstoneBodyV1 {
                    basis_generation: 1,
                    content_id,
                    domain_context: String::from(TOMBSTONE_DOMAIN),
                    kind,
                    locator: loc.clone(),
                    namespace_id: String::from("ns/tomb"),
                    observed_at,
                    sequence,
                    signer_id: String::from("writer"),
                    key: signing_key.verifying_key().to_bytes(),
                    suite: String::from(SUITE_ED25519),
                    tenant_scope: String::from("tenant/tomb"),
                },
                &signing_key,
            )
            .map_err(|err| TestCaseError::fail(format!("sign tombstone {sequence}: {err}")))
        };

        // Sequence 1: Stale moves Fresh -> Stale and revokes VerifiedPresent.
        let t1 = make_tomb(TombstoneKind::Stale, 1, 101)?;
        index
            .apply_tombstone(&t1)
            .map_err(|err| TestCaseError::fail(format!("apply t1: {err}")))?;
        prop_assert_eq!(index.entry(&content_id, &loc).map(|e| e.state), Some(LocationState::Stale));
        prop_assert_eq!(pub_auth.view(&index).acknowledge(&content_id, &loc), AckResult::NotPresent);

        // Sequence 2: Delete moves Stale -> Deleted.
        let t2 = make_tomb(TombstoneKind::Delete, 2, 102)?;
        index
            .apply_tombstone(&t2)
            .map_err(|err| TestCaseError::fail(format!("apply t2: {err}")))?;
        prop_assert_eq!(index.entry(&content_id, &loc).map(|e| e.state), Some(LocationState::Deleted));

        // Sequence 3: A later Stale tombstone must NEVER resurrect Deleted -> Stale.
        let t3 = make_tomb(TombstoneKind::Stale, 3, 103)?;
        index
            .apply_tombstone(&t3)
            .map_err(|err| TestCaseError::fail(format!("apply t3: {err}")))?;
        prop_assert_eq!(index.entry(&content_id, &loc).map(|e| e.state), Some(LocationState::Deleted));

        // Out-of-order tombstone (sequence <= 3) must be rejected.
        let t_ooo = make_tomb(TombstoneKind::Delete, 3, 104)?;
        prop_assert_eq!(index.apply_tombstone(&t_ooo), Err(LocationIndexError::OutOfOrder));
    }
}
