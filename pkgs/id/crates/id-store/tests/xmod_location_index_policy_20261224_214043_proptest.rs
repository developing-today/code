//! Property-based tests for `id_store::location_index` and
//! `id_store::location_policy` (2026-12-24T21:40:43Z audit batch).
//!
//! Covers:
//! 1. Scope label boundary validation (`0`, `1..=MAX_LABEL_BYTES`, and
//!    `MAX_LABEL_BYTES + 1` bytes) across both `LocationIndex::new` and
//!    `ScopeAuthorization::for_scope`.
//! 2. `LocationAssertion` canonical CBOR `to_value`/`from_value` round-trips
//!    and token round-trips for `AccessClass`, `LocationState`, and
//!    `TombstoneKind`, plus unknown-token rejection (`class() == "field"`).
//! 3. Ed25519-signed `LocationTombstoneV1` canonical CBOR round-trips,
//!    deterministic `tombstone_id`, signature-tamper detection (`BadSignature`),
//!    key-mismatch rejection (`KeyMismatch`), and unsupported-suite rejection.
//! 4. `LocationIndex::from_entries` cursor pairing invariants (paired vs.
//!    mismatched head/tombstone fields) and `encode`/`decode` persistence
//!    round-trip fidelity.
//! 5. `ScopeAuthorization` visibility matrix across all `Option<AccessClass>`
//!    variants, `LocationState` variants, `AckResult` vs. `ExternalAck`
//!    coalescing, and cross-scope non-interference.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::SUITE_ED25519;
use id_store::location_index::{
    AccessClass, LocationAssertion, LocationEntry, LocationIndex, LocationIndexError,
    LocationState, LocationTombstoneV1, MAX_LABEL_BYTES, ScopeCursor, TOMBSTONE_DOMAIN,
    TombstoneBodyV1, TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::sidecar_snapshot::SnapshotId;
use proptest::prelude::*;

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn tombstone_kind_strategy() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

fn make_locator(idx: u8) -> Result<TypedLocator, TestCaseError> {
    TypedLocator::parse_tagged(&format!("r2/acct-1/bucket-1/obj-{idx:03}"))
        .map_err(|err| TestCaseError::fail(format!("locator parse failed: {err}")))
}

fn make_tombstone_body(
    key: &SigningKey,
    ns: &str,
    tenant: &str,
    content_id: ContentId,
    locator: TypedLocator,
    kind: TombstoneKind,
    basis_generation: u64,
    sequence: u64,
    observed_at: u64,
) -> TombstoneBodyV1 {
    TombstoneBodyV1 {
        basis_generation,
        content_id,
        domain_context: TOMBSTONE_DOMAIN.to_owned(),
        kind,
        locator,
        namespace_id: ns.to_owned(),
        observed_at,
        sequence,
        signer_id: "auditor-1".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        tenant_scope: tenant.to_owned(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn scope_label_boundary_lengths_enforced_consistently(
        ns_len in 0_usize..=(MAX_LABEL_BYTES + 8),
        tenant_len in 0_usize..=(MAX_LABEL_BYTES + 8),
    ) {
        let ns = "n".repeat(ns_len);
        let tenant = "t".repeat(tenant_len);
        let expected_ok = (1..=MAX_LABEL_BYTES).contains(&ns_len)
            && (1..=MAX_LABEL_BYTES).contains(&tenant_len);

        let idx_res = LocationIndex::new(&ns, &tenant);
        let auth_res = ScopeAuthorization::for_scope(&ns, &tenant);

        prop_assert_eq!(idx_res.is_ok(), expected_ok);
        prop_assert_eq!(auth_res.is_ok(), expected_ok);

        if let Err(err) = idx_res {
            prop_assert_eq!(err.class(), "field");
        }
        if let Err(err) = auth_res {
            prop_assert_eq!(err.class(), "field");
        }
    }

    #[test]
    fn assertion_and_enum_token_roundtrips(
        digest in prop::array::uniform32(any::<u8>()),
        loc_idx in any::<u8>(),
        ns in "[a-z][a-z0-9/_-]{0,16}",
        tenant in "[a-z][a-z0-9/_-]{0,16}",
        occ in prop::option::of("[a-z0-9_-]{1,12}"),
        src_ver in prop::option::of("[a-z0-9_-]{1,12}"),
        observed_at in any::<u64>(),
        access_class in access_class_strategy(),
        state in location_state_strategy(),
        tkind in tombstone_kind_strategy(),
        bad_token in "unknown-[a-z0-9]{1,8}",
    ) {
        prop_assert_eq!(
            AccessClass::from_token(access_class.token()),
            Ok(access_class)
        );
        prop_assert_eq!(LocationState::from_token(state.token()), Ok(state));
        prop_assert_eq!(TombstoneKind::from_token(tkind.token()), Ok(tkind));

        prop_assert!(AccessClass::from_token(&bad_token).is_err());
        prop_assert!(LocationState::from_token(&bad_token).is_err());
        prop_assert!(TombstoneKind::from_token(&bad_token).is_err());

        let assertion = LocationAssertion {
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            occurrence_ref: occ,
            source_version_ref: src_ver,
            locator: make_locator(loc_idx)?,
            namespace_id: ns,
            tenant_scope: tenant,
            observed_at,
            access_class,
            signer: "signer-alpha".to_owned(),
        };
        let val = assertion
            .to_value()
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let decoded = LocationAssertion::from_value(&val)
            .map_err(|err| TestCaseError::fail(format!("from_value failed: {err}")))?;
        prop_assert_eq!(decoded, assertion);
    }

    #[test]
    fn signed_tombstone_roundtrip_tamper_and_key_mismatch(
        key_seed in 1_u8..=250_u8,
        digest in prop::array::uniform32(any::<u8>()),
        loc_idx in any::<u8>(),
        kind in tombstone_kind_strategy(),
        basis_generation in 0_u64..1_000_u64,
        sequence in 0_u64..1_000_u64,
        observed_at in any::<u64>(),
        flip_byte in 0_usize..64_usize,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);
        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
        let loc = make_locator(loc_idx)?;

        let body = make_tombstone_body(
            &key,
            "ns/audit",
            "tenant/audit",
            cid,
            loc,
            kind,
            basis_generation,
            sequence,
            observed_at,
        );

        let mismatch_err = LocationTombstoneV1::sign(body.clone(), &wrong_key);
        prop_assert_eq!(mismatch_err, Err(LocationIndexError::KeyMismatch));

        let mut bad_suite_body = body.clone();
        bad_suite_body.suite = "rsa-2048".to_owned();
        let suite_err = LocationTombstoneV1::sign(bad_suite_body, &key);
        prop_assert!(matches!(
            suite_err,
            Err(LocationIndexError::UnsupportedSuite(_))
        ));

        let signed = LocationTombstoneV1::sign(body, &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(signed.verify().is_ok());

        let bytes = signed
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
        let decoded = LocationTombstoneV1::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded.clone(), signed.clone());
        prop_assert_eq!(
            decoded.tombstone_id(),
            signed.tombstone_id()
        );

        let mut tampered = signed;
        tampered.signature[flip_byte] ^= 0x01;
        prop_assert_eq!(tampered.verify(), Err(LocationIndexError::BadSignature));
    }

    #[test]
    fn location_index_from_entries_cursor_validation_and_persistence_roundtrip(
        head_gen in prop::option::of(0_u64..100_u64),
        snap_digest in prop::array::uniform32(any::<u8>()),
        tomb_basis in prop::option::of(0_u64..100_u64),
        tomb_seq in 0_u64..100_u64,
        entry_specs in prop::collection::vec(
            (
                0_u8..16_u8,
                0_u8..16_u8,
                location_state_strategy(),
                prop::option::of(access_class_strategy()),
                any::<u64>(),
            ),
            0..=12,
        ),
    ) {
        let snap_id = SnapshotId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, snap_digest));

        let mismatched_head = ScopeCursor {
            head_generation: Some(1),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert!(
            LocationIndex::from_entries("ns/a", "tenant/a", mismatched_head, None, Vec::new())
                .is_err()
        );

        let mismatched_tomb = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: Some(0),
            last_tombstone_sequence: None,
        };
        prop_assert!(
            LocationIndex::from_entries("ns/a", "tenant/a", mismatched_tomb, None, Vec::new())
                .is_err()
        );

        let valid_cursor = ScopeCursor {
            head_generation: head_gen,
            head_snapshot_id: head_gen.map(|_| snap_id),
            last_tombstone_basis: tomb_basis,
            last_tombstone_sequence: tomb_basis.map(|_| tomb_seq),
        };

        let mut entries = Vec::with_capacity(entry_specs.len());
        for (cid_tag, loc_idx, state, access_class, observed_at) in entry_specs {
            let cid = ContentId::new(HashProfile::RawBlake3_256, [cid_tag; 32]);
            let loc = make_locator(loc_idx)?;
            entries.push(LocationEntry {
                content_id: cid,
                locator: loc,
                state,
                occurrence_ref: None,
                source_version_ref: None,
                observed_at,
                access_class,
                signer: "writer-1".to_owned(),
                asserted_by: access_class.map(|_| snap_id),
                asserted_generation: access_class.map(|_| 0),
                tombstoned_by: None,
            });
        }

        let index = LocationIndex::from_entries(
            "ns/persist",
            "tenant/persist",
            valid_cursor.clone(),
            None,
            entries,
        )
        .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;

        let encoded = index
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = LocationIndex::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

        prop_assert_eq!(decoded.namespace_id(), index.namespace_id());
        prop_assert_eq!(decoded.tenant_scope(), index.tenant_scope());
        prop_assert_eq!(decoded.cursor(), valid_cursor);
        prop_assert_eq!(decoded.len(), index.len());
        prop_assert_eq!(decoded, index);
    }

    #[test]
    fn policy_visibility_matrix_acknowledgement_coalescing_and_non_interference(
        cid_tag in any::<u8>(),
        loc_idx in any::<u8>(),
        state in location_state_strategy(),
        access_class in prop::option::of(access_class_strategy()),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
        same_scope in any::<bool>(),
    ) {
        let cid = ContentId::new(HashProfile::RawBlake3_256, [cid_tag; 32]);
        let loc = make_locator(loc_idx)?;
        let entry = LocationEntry {
            content_id: cid,
            locator: loc.clone(),
            state,
            occurrence_ref: None,
            source_version_ref: None,
            observed_at: 1_700_000_000,
            access_class,
            signer: "writer-1".to_owned(),
            asserted_by: None,
            asserted_generation: None,
            tombstoned_by: None,
        };

        let index = LocationIndex::from_entries(
            "ns/home",
            "tenant/home",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            vec![entry.clone()],
        )
        .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;

        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns/home", "tenant/home")
                .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err}")))?
        } else {
            ScopeAuthorization::for_scope("ns/foreign", "tenant/foreign")
                .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err}")))?
        }
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let expected_visible = match access_class {
            Some(AccessClass::Public) => public_visible || same_scope,
            Some(AccessClass::Scope) | None => same_scope,
            Some(AccessClass::StoredUnverified) => same_scope && unverified_visible,
        };

        prop_assert_eq!(auth.is_visible(&index, &entry), expected_visible);

        let view = auth.view(&index);
        prop_assert_eq!(view.visible_len(), usize::from(expected_visible));
        prop_assert_eq!(view.is_visibly_empty(), !expected_visible);
        prop_assert_eq!(view.projection().len(), view.visible_len());
        prop_assert_eq!(view.candidate_count(&cid), usize::from(expected_visible));
        prop_assert_eq!(view.entry(&cid, &loc).is_some(), expected_visible);

        let ack = view.acknowledge(&cid, &loc);
        let ext = view.acknowledge_external(&cid, &loc);
        let expected_ack = if !expected_visible {
            AckResult::NotPresent
        } else {
            match state {
                LocationState::Fresh => AckResult::VerifiedPresent,
                LocationState::Unverified => AckResult::Indeterminate,
                LocationState::Stale | LocationState::Deleted => AckResult::NotPresent,
            }
        };
        prop_assert_eq!(ack, expected_ack);

        let expected_ext = match expected_ack {
            AckResult::VerifiedPresent => ExternalAck::VerifiedPresent,
            AckResult::NotPresent | AckResult::Indeterminate => ExternalAck::NotVerifiedPresent,
        };
        prop_assert_eq!(ext, expected_ext);

        let anon = ScopeAuthorization::anonymous();
        prop_assert!(anon.view(&index).is_visibly_empty());
        prop_assert_eq!(
            anon.view(&index).acknowledge_external(&cid, &loc),
            ExternalAck::NotVerifiedPresent
        );
    }
}
