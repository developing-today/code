//! Property-based tests for `id_store::location_index`
//! (run `20270102-094307`, Refs #10255, #9115, #10200, #9083, #4405).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::SUITE_ED25519;
use id_store::location_index::{
    AccessClass, LOCATIONS_VIEW_KEY, LocationAssertion, LocationIndex, LocationState,
    LocationTombstoneV1, MAX_LABEL_BYTES, ScopeCursor, TOMBSTONE_DOMAIN, TombstoneBodyV1,
    TombstoneKind, decode_assertions,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, encode_view};
use proptest::prelude::*;

const SIDECAR_DOMAIN: &str = "id.sidecar-snapshot/v1";

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,31}"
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

fn arb_locator_str() -> impl Strategy<Value = String> {
    prop_oneof![
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}")
            .prop_map(|(acct, bucket, key)| format!("r2/{acct}/{bucket}/blob/{key}")),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,12}")
            .prop_map(|(host, key)| format!("laptop/{host}/data/{key}")),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", "[a-z0-9]{1,12}").prop_map(|(acct, fid, slug)| {
            format!("drive/{acct}/{fid}/https://drive.google.com/file/d/{slug}")
        }),
    ]
}

fn parse_locator(raw: &str) -> Result<TypedLocator, TestCaseError> {
    TypedLocator::parse_tagged(raw).map_err(|err| TestCaseError::fail(format!("locator: {err}")))
}

fn content_id_of(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|err| TestCaseError::fail(format!("content_id: {err}")))
}

fn build_snapshot(
    subject_cid: ContentId,
    namespace_id: &str,
    tenant_scope: &str,
    signer_id: &str,
    generation: u64,
    parent_snapshot_id: Option<id_store::sidecar_snapshot::SnapshotId>,
    created_at: u64,
    assertions: &[LocationAssertion],
    signing_key: &SigningKey,
) -> Result<SidecarEnvelopeV1, TestCaseError> {
    let mut assertion_values = Vec::with_capacity(assertions.len());
    for assertion in assertions {
        let value = assertion
            .to_value()
            .map_err(|err| TestCaseError::fail(format!("assertion to_value: {err}")))?;
        assertion_values.push(value);
    }
    let mut view = BTreeMap::new();
    view.insert(
        LOCATIONS_VIEW_KEY.to_owned(),
        Value::Array(assertion_values),
    );
    let payload = encode_view(&view)
        .map_err(|err| TestCaseError::fail(format!("encode_view: {err}")))?;
    let body = SidecarBodyV1::for_payload(
        subject_cid,
        namespace_id.to_owned(),
        tenant_scope.to_owned(),
        generation,
        parent_snapshot_id,
        created_at,
        SIDECAR_DOMAIN.to_owned(),
        signer_id.to_owned(),
        signing_key.verifying_key().to_bytes(),
        HashProfile::RawBlake3_256,
        &payload,
    )
    .map_err(|err| TestCaseError::fail(format!("SidecarBodyV1::for_payload: {err}")))?;
    SidecarEnvelopeV1::sign(body, payload, signing_key)
        .map_err(|err| TestCaseError::fail(format!("SidecarEnvelopeV1::sign: {err}")))
}

fn build_tombstone(
    content_id: ContentId,
    locator: TypedLocator,
    namespace_id: &str,
    tenant_scope: &str,
    signer_id: &str,
    basis_generation: u64,
    sequence: u64,
    kind: TombstoneKind,
    observed_at: u64,
    signing_key: &SigningKey,
) -> Result<LocationTombstoneV1, TestCaseError> {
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
    LocationTombstoneV1::sign(body, signing_key)
        .map_err(|err| TestCaseError::fail(format!("LocationTombstoneV1::sign: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enum_tokens_roundtrip_and_reject_unknown(
        class in arb_access_class(),
        state in arb_location_state(),
        kind in arb_tombstone_kind(),
        bad in "[a-z_]{1,24}".prop_filter("must not match known tokens", |s| {
            !matches!(
                s.as_str(),
                "public"
                    | "scope"
                    | "stored_unverified"
                    | "fresh"
                    | "stale"
                    | "deleted"
                    | "unverified"
                    | "delete"
            )
        }),
    ) {
        prop_assert_eq!(AccessClass::from_token(class.token()), Ok(class));
        prop_assert_eq!(LocationState::from_token(state.token()), Ok(state));
        prop_assert_eq!(TombstoneKind::from_token(kind.token()), Ok(kind));

        match AccessClass::from_token(&bad) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(val) => return Err(TestCaseError::fail(format!("unexpected AccessClass: {val:?}"))),
        }
        match LocationState::from_token(&bad) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(val) => return Err(TestCaseError::fail(format!("unexpected LocationState: {val:?}"))),
        }
        match TombstoneKind::from_token(&bad) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(val) => return Err(TestCaseError::fail(format!("unexpected TombstoneKind: {val:?}"))),
        }
    }

    #[test]
    fn location_assertion_roundtrip_and_unknown_critical_field_rejected(
        payload_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        locator_raw in arb_locator_str(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer in arb_label(),
        observed_at in any::<u64>(),
        access_class in arb_access_class(),
        occurrence_ref in prop::option::of(arb_label()),
        source_version_ref in prop::option::of(arb_label()),
        extra_key in "x_[a-z]{1,12}",
    ) {
        let content_id = content_id_of(&payload_bytes)?;
        let locator = parse_locator(&locator_raw)?;
        let assertion = LocationAssertion {
            content_id,
            occurrence_ref,
            source_version_ref,
            locator,
            namespace_id,
            tenant_scope,
            observed_at,
            access_class,
            signer,
        };
        let value = assertion
            .to_value()
            .map_err(|err| TestCaseError::fail(format!("to_value: {err}")))?;
        let decoded = LocationAssertion::from_value(&value)
            .map_err(|err| TestCaseError::fail(format!("from_value: {err}")))?;
        prop_assert_eq!(decoded, assertion);

        if let Value::Map(mut entries) = value {
            entries.push((Value::Text(extra_key), Value::UInt(1)));
            match LocationAssertion::from_value(&Value::Map(entries)) {
                Err(err) => prop_assert_eq!(err.class(), "cbor"),
                Ok(_) => return Err(TestCaseError::fail("unknown critical field should reject")),
            }
        } else {
            return Err(TestCaseError::fail("expected CBOR map"));
        }

        let empty_view: BTreeMap<String, Value> = BTreeMap::new();
        let empty_assertions = decode_assertions(&empty_view)
            .map_err(|err| TestCaseError::fail(format!("decode_assertions empty: {err}")))?;
        prop_assert!(empty_assertions.is_empty());

        let mut bad_view = BTreeMap::new();
        bad_view.insert(LOCATIONS_VIEW_KEY.to_owned(), Value::UInt(7));
        match decode_assertions(&bad_view) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("non-array locations view should reject")),
        }
    }

    #[test]
    fn tombstone_sign_decode_verify_id_determinism_and_tamper_detection(
        secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        locator_raw in arb_locator_str(),
        namespace_id in arb_label(),
        tenant_scope in arb_label(),
        signer_id in arb_label(),
        kind in arb_tombstone_kind(),
        basis_generation in 0u64..1000,
        sequence in 0u64..1000,
        observed_at in any::<u64>(),
        flip_idx in 0usize..64,
        flip_bit in 0u8..8,
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let content_id = content_id_of(&payload_bytes)?;
        let locator = parse_locator(&locator_raw)?;
        let tombstone = build_tombstone(
            content_id,
            locator.clone(),
            &namespace_id,
            &tenant_scope,
            &signer_id,
            basis_generation,
            sequence,
            kind,
            observed_at,
            &signing_key,
        )?;
        let id_before = tombstone
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id: {err}")))?;
        let encoded = tombstone
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes: {err}")))?;
        let decoded = LocationTombstoneV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode: {err}")))?;
        prop_assert_eq!(&decoded, &tombstone);
        decoded
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify: {err}")))?;
        let id_after = decoded
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id after: {err}")))?;
        prop_assert_eq!(id_before, id_after);

        let mut tampered = decoded;
        if let Some(byte) = tampered.signature.get_mut(flip_idx) {
            *byte ^= 1u8 << flip_bit;
        }
        match tampered.verify() {
            Err(err) => prop_assert_eq!(err.class(), "bad_signature"),
            Ok(()) => return Err(TestCaseError::fail("tampered signature should fail verify")),
        }

        let other_key = SigningKey::from_bytes(&other_secret);
        if other_key.verifying_key().to_bytes() != signing_key.verifying_key().to_bytes() {
            let mismatch_body = TombstoneBodyV1 {
                basis_generation,
                content_id,
                domain_context: TOMBSTONE_DOMAIN.to_owned(),
                kind,
                locator,
                namespace_id,
                observed_at,
                sequence,
                signer_id,
                key: signing_key.verifying_key().to_bytes(),
                suite: SUITE_ED25519.to_owned(),
                tenant_scope,
            };
            match LocationTombstoneV1::sign(mismatch_body, &other_key) {
                Err(err) => prop_assert_eq!(err.class(), "key_mismatch"),
                Ok(_) => return Err(TestCaseError::fail("key mismatch should reject")),
            }
        }
    }

    #[test]
    fn scope_label_bounds_enforced_at_index_construction(
        valid_ns in arb_label(),
        valid_tenant in arb_label(),
        over_extra in 1usize..32,
    ) {
        let index = LocationIndex::new(&valid_ns, &valid_tenant)
            .map_err(|err| TestCaseError::fail(format!("valid new: {err}")))?;
        prop_assert_eq!(index.namespace_id(), valid_ns.as_str());
        prop_assert_eq!(index.tenant_scope(), valid_tenant.as_str());
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.len(), 0);

        match LocationIndex::new("", &valid_tenant) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("empty namespace should reject")),
        }
        match LocationIndex::new(&valid_ns, "") {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("empty tenant_scope should reject")),
        }
        let too_long = "a".repeat(MAX_LABEL_BYTES + over_extra);
        match LocationIndex::new(&too_long, &valid_tenant) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("overlong namespace should reject")),
        }
        match LocationIndex::new(&valid_ns, &too_long) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("overlong tenant_scope should reject")),
        }
    }

    #[test]
    fn snapshot_harvest_omission_invariance_and_scope_signer_isolation(
        secret in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 1..=32),
        loc_a_raw in arb_locator_str(),
        loc_b_raw in arb_locator_str(),
        class_a in arb_access_class(),
        class_b in arb_access_class(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        t0 in 1u64..1_000_000,
    ) {
        prop_assume!(loc_a_raw != loc_b_raw);
        let signing_key = SigningKey::from_bytes(&secret);
        let dispatch = ProfileDispatch::default();
        let cid = content_id_of(&payload_a)?;
        let loc_a = parse_locator(&loc_a_raw)?;
        let loc_b = parse_locator(&loc_b_raw)?;

        let assertions = vec![
            LocationAssertion {
                content_id: cid,
                occurrence_ref: Some("occ-1".to_owned()),
                source_version_ref: None,
                locator: loc_a.clone(),
                namespace_id: ns.clone(),
                tenant_scope: tenant.clone(),
                observed_at: t0,
                access_class: class_a,
                signer: signer.clone(),
            },
            LocationAssertion {
                content_id: cid,
                occurrence_ref: None,
                source_version_ref: Some("ver-2".to_owned()),
                locator: loc_b.clone(),
                namespace_id: ns.clone(),
                tenant_scope: tenant.clone(),
                observed_at: t0.saturating_add(1),
                access_class: class_b,
                signer: signer.clone(),
            },
        ];

        let env0 = build_snapshot(
            cid,
            &ns,
            &tenant,
            &signer,
            0,
            None,
            t0,
            &assertions,
            &signing_key,
        )?;
        let snap0_id = env0
            .snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("snap0_id: {err}")))?;

        let mut index = LocationIndex::new(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("new: {err}")))?;
        let outcome0 = index
            .apply_snapshot(&env0, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("apply_snapshot 0: {err}")))?;
        prop_assert_eq!(outcome0.asserted, 2);
        prop_assert_eq!(outcome0.withheld, 0);
        prop_assert_eq!(outcome0.fresh + outcome0.unverified, 2);
        prop_assert_eq!(index.len(), 2);
        prop_assert_eq!(index.locations_for(&cid).len(), 2);

        // S3.38: a later snapshot omitting all locations leaves entries intact.
        let env1_empty = build_snapshot(
            cid,
            &ns,
            &tenant,
            &signer,
            1,
            Some(snap0_id),
            t0.saturating_add(10),
            &[],
            &signing_key,
        )?;
        let outcome1 = index
            .apply_snapshot(&env1_empty, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("apply_snapshot 1: {err}")))?;
        prop_assert_eq!(outcome1.asserted, 0);
        prop_assert_eq!(index.len(), 2);
        prop_assert!(index.entry(&cid, &loc_a).is_some());
        prop_assert!(index.entry(&cid, &loc_b).is_some());

        // Cross-scope snapshot must reject without mutating index.
        let snapshot_before = index.clone();
        let other_ns = format!("{ns}z");
        let env_wrong_scope = build_snapshot(
            cid,
            &other_ns,
            &tenant,
            &signer,
            2,
            env1_empty.snapshot_id().ok(),
            t0.saturating_add(20),
            &[],
            &signing_key,
        )?;
        match index.apply_snapshot(&env_wrong_scope, &dispatch) {
            Err(err) => prop_assert_eq!(err.class(), "scope_mismatch"),
            Ok(_) => return Err(TestCaseError::fail("wrong scope snapshot should reject")),
        }
        prop_assert_eq!(&index, &snapshot_before);

        // Assertion whose signer disagrees with signed body must reject atomically.
        let bad_signer = format!("{signer}x");
        let bad_assertion = LocationAssertion {
            content_id: cid,
            occurrence_ref: None,
            source_version_ref: None,
            locator: loc_a,
            namespace_id: ns.clone(),
            tenant_scope: tenant.clone(),
            observed_at: t0.saturating_add(25),
            access_class: AccessClass::Public,
            signer: bad_signer,
        };
        let env_bad_signer = build_snapshot(
            cid,
            &ns,
            &tenant,
            &signer,
            2,
            env1_empty.snapshot_id().ok(),
            t0.saturating_add(25),
            &[bad_assertion],
            &signing_key,
        )?;
        match index.apply_snapshot(&env_bad_signer, &dispatch) {
            Err(err) => prop_assert_eq!(err.class(), "assertion_signer_mismatch"),
            Ok(_) => return Err(TestCaseError::fail("mismatched assertion signer should reject")),
        }
        prop_assert_eq!(&index, &snapshot_before);
    }

    #[test]
    fn delete_tombstone_dominates_stale_and_order_guards_reject(
        secret in any::<[u8; 32]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 1..=32),
        locator_raw in arb_locator_str(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        t0 in 1u64..1_000_000,
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let dispatch = ProfileDispatch::default();
        let cid = content_id_of(&payload_bytes)?;
        let loc = parse_locator(&locator_raw)?;

        let assertion = LocationAssertion {
            content_id: cid,
            occurrence_ref: None,
            source_version_ref: None,
            locator: loc.clone(),
            namespace_id: ns.clone(),
            tenant_scope: tenant.clone(),
            observed_at: t0,
            access_class: AccessClass::Public,
            signer: signer.clone(),
        };
        let env0 = build_snapshot(
            cid,
            &ns,
            &tenant,
            &signer,
            0,
            None,
            t0,
            &[assertion],
            &signing_key,
        )?;
        let mut index = LocationIndex::new(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("new: {err}")))?;
        index
            .apply_snapshot(&env0, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("apply_snapshot: {err}")))?;

        // Tombstone ahead of head generation must reject with basis_ahead.
        let ahead_tomb = build_tombstone(
            cid,
            loc.clone(),
            &ns,
            &tenant,
            &signer,
            1,
            1,
            TombstoneKind::Stale,
            t0.saturating_add(1),
            &signing_key,
        )?;
        match index.apply_tombstone(&ahead_tomb) {
            Err(err) => prop_assert_eq!(err.class(), "basis_ahead"),
            Ok(()) => return Err(TestCaseError::fail("basis ahead should reject")),
        }

        // Delete at (basis=0, seq=1) transitions to Deleted.
        let del_tomb = build_tombstone(
            cid,
            loc.clone(),
            &ns,
            &tenant,
            &signer,
            0,
            1,
            TombstoneKind::Delete,
            t0.saturating_add(2),
            &signing_key,
        )?;
        index
            .apply_tombstone(&del_tomb)
            .map_err(|err| TestCaseError::fail(format!("apply delete tombstone: {err}")))?;
        let entry_after_del = index
            .entry(&cid, &loc)
            .ok_or_else(|| TestCaseError::fail("missing entry after delete"))?;
        prop_assert_eq!(entry_after_del.state, LocationState::Deleted);

        // Duplicate sequence must reject with out_of_order.
        match index.apply_tombstone(&del_tomb) {
            Err(err) => prop_assert_eq!(err.class(), "out_of_order"),
            Ok(()) => return Err(TestCaseError::fail("duplicate tombstone should reject")),
        }

        // Subsequent Stale at (basis=0, seq=2) must NOT resurrect Deleted.
        let stale_tomb = build_tombstone(
            cid,
            loc.clone(),
            &ns,
            &tenant,
            &signer,
            0,
            2,
            TombstoneKind::Stale,
            t0.saturating_add(3),
            &signing_key,
        )?;
        index
            .apply_tombstone(&stale_tomb)
            .map_err(|err| TestCaseError::fail(format!("apply stale tombstone: {err}")))?;
        let entry_after_stale = index
            .entry(&cid, &loc)
            .ok_or_else(|| TestCaseError::fail("missing entry after stale"))?;
        prop_assert_eq!(entry_after_stale.state, LocationState::Deleted);
    }

    #[test]
    fn rebuild_is_arrival_order_invariant_and_encode_decode_roundtrips(
        secret in any::<[u8; 32]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 1..=32),
        loc_a_raw in arb_locator_str(),
        loc_b_raw in arb_locator_str(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        t0 in 1u64..1_000_000,
    ) {
        prop_assume!(loc_a_raw != loc_b_raw);
        let signing_key = SigningKey::from_bytes(&secret);
        let dispatch = ProfileDispatch::default();
        let cid = content_id_of(&payload_bytes)?;
        let loc_a = parse_locator(&loc_a_raw)?;
        let loc_b = parse_locator(&loc_b_raw)?;

        let a0 = LocationAssertion {
            content_id: cid,
            occurrence_ref: None,
            source_version_ref: None,
            locator: loc_a.clone(),
            namespace_id: ns.clone(),
            tenant_scope: tenant.clone(),
            observed_at: t0,
            access_class: AccessClass::Public,
            signer: signer.clone(),
        };
        let env0 = build_snapshot(cid, &ns, &tenant, &signer, 0, None, t0, &[a0], &signing_key)?;
        let snap0_id = env0
            .snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("snap0_id: {err}")))?;

        let tomb0 = build_tombstone(
            cid,
            loc_a.clone(),
            &ns,
            &tenant,
            &signer,
            0,
            1,
            TombstoneKind::Stale,
            t0.saturating_add(1),
            &signing_key,
        )?;

        let a1 = LocationAssertion {
            content_id: cid,
            occurrence_ref: Some("occ-2".to_owned()),
            source_version_ref: None,
            locator: loc_b.clone(),
            namespace_id: ns.clone(),
            tenant_scope: tenant.clone(),
            observed_at: t0.saturating_add(5),
            access_class: AccessClass::StoredUnverified,
            signer: signer.clone(),
        };
        let env1 = build_snapshot(
            cid,
            &ns,
            &tenant,
            &signer,
            1,
            Some(snap0_id),
            t0.saturating_add(5),
            &[a1],
            &signing_key,
        )?;

        let tomb1 = build_tombstone(
            cid,
            loc_b,
            &ns,
            &tenant,
            &signer,
            1,
            1,
            TombstoneKind::Delete,
            t0.saturating_add(6),
            &signing_key,
        )?;

        // Incremental fold in canonical order.
        let mut incremental = LocationIndex::new(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("new: {err}")))?;
        incremental
            .apply_snapshot(&env0, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("apply env0: {err}")))?;
        incremental
            .apply_tombstone(&tomb0)
            .map_err(|err| TestCaseError::fail(format!("apply tomb0: {err}")))?;
        incremental
            .apply_snapshot(&env1, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("apply env1: {err}")))?;
        incremental
            .apply_tombstone(&tomb1)
            .map_err(|err| TestCaseError::fail(format!("apply tomb1: {err}")))?;

        // Rebuild from reversed arrival order must yield identical projection and cursor.
        let rebuilt = LocationIndex::rebuild(
            &ns,
            &tenant,
            &[env1, env0],
            &[tomb1, tomb0],
            &dispatch,
        )
        .map_err(|err| TestCaseError::fail(format!("rebuild: {err}")))?;
        prop_assert_eq!(&rebuilt, &incremental);
        prop_assert_eq!(rebuilt.cursor(), incremental.cursor());

        // Encode/decode roundtrip preserves equality when last event is a tombstone at head.
        let encoded = rebuilt
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode: {err}")))?;
        let decoded = LocationIndex::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode: {err}")))?;
        prop_assert_eq!(&decoded, &rebuilt);

        // from_entries rejects split cursors.
        let split_head = ScopeCursor {
            head_generation: Some(0),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        match LocationIndex::from_entries(&ns, &tenant, split_head, None, Vec::new()) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("split head cursor should reject")),
        }

        let split_tomb = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: Some(0),
            last_tombstone_sequence: None,
        };
        match LocationIndex::from_entries(&ns, &tenant, split_tomb, None, Vec::new()) {
            Err(err) => prop_assert_eq!(err.class(), "field"),
            Ok(_) => return Err(TestCaseError::fail("split tombstone cursor should reject")),
        }
    }
}
