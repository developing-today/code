//! Cross-module property-based integration tests for `location_policy`,
//! `location_index`, and `sidecar_snapshot`.
//!
//! Validates:
//! - Non-interference / zero-leakage: inserting arbitrary `Scope` or
//!   `StoredUnverified` assertions causes zero change in any output visible to
//!   anonymous (with or without `public_visible`) or foreign-scope callers.
//! - External acknowledgement coalescing: `acknowledge_external` returns
//!   `VerifiedPresent` iff `acknowledge` returns `VerifiedPresent`, collapsing
//!   `NotPresent` and `Indeterminate` into `NotVerifiedPresent`.
//! - Tombstone monotonicity and privacy: `Delete` tombstones irreversibly move
//!   entries to `Deleted` (ignoring later `Stale` tombstones) and tombstone-only
//!   entries remain invisible outside the owning scope.
//! - Signed `SidecarEnvelopeV1` verification, `LocationIndex::encode`/`decode`
//!   round-trips, and `projection().len() == visible_len()`.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::hash_profile::ProfileDispatch;
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    LocationIndex, LocationState, LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1,
    TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, encode_view};
use proptest::prelude::*;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "ns/alpha";
const TENANT: &str = "tenant/a";
const DOMAIN: &str = "id.sidecar/v1";
const SIGNER: &str = "sidecar-writer";

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[0x42; 32])
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn content_id_for(tag: u8) -> ContentId {
    ContentId::of_bytes(PROFILE, &[b'c', tag]).unwrap()
}

fn locator_str(idx: u8) -> String {
    format!("r2/acct/bucket/obj-{idx}")
}

fn content_id_value(id: &ContentId) -> Value {
    Value::Map(vec![
        (text("digest"), Value::Bytes(id.digest().to_vec())),
        (text("profile"), text(id.profile().token())),
    ])
}

fn assertion_value(content: &ContentId, locator: &str, access_class: &str) -> Value {
    let mut entries: Vec<(&str, Value)> = vec![
        ("access_class", text(access_class)),
        ("content_id", content_id_value(content)),
        ("locator", text(locator)),
        ("namespace", text(NAMESPACE)),
        ("observed_at", Value::UInt(1_000)),
        ("signer", text(SIGNER)),
        ("tenant_scope", text(TENANT)),
    ];
    entries.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (text(k), v))
            .collect::<Vec<_>>(),
    )
}

fn build_snapshot(
    generation: u64,
    parent: Option<id_store::sidecar_snapshot::SnapshotId>,
    assertions: &[(ContentId, String, &'static str)],
    key: &SigningKey,
) -> SidecarEnvelopeV1 {
    let mut view: BTreeMap<String, Value> = BTreeMap::new();
    if !assertions.is_empty() {
        view.insert(
            "locations".to_owned(),
            Value::Array(
                assertions
                    .iter()
                    .map(|(c, loc, cls)| assertion_value(c, loc, cls))
                    .collect(),
            ),
        );
    }
    let payload = encode_view(&view).unwrap();
    let body = SidecarBodyV1::for_payload(
        content_id_for(0xFF),
        NAMESPACE.to_owned(),
        TENANT.to_owned(),
        generation,
        parent,
        1_700_000_000_000 + generation,
        DOMAIN.to_owned(),
        SIGNER.to_owned(),
        key.verifying_key().to_bytes(),
        PROFILE,
        &payload,
    )
    .unwrap();
    SidecarEnvelopeV1::sign(body, payload, key).unwrap()
}

fn build_tombstone(
    basis: u64,
    sequence: u64,
    kind: TombstoneKind,
    target: &ContentId,
    locator: &str,
    key: &SigningKey,
) -> LocationTombstoneV1 {
    let body = TombstoneBodyV1 {
        basis_generation: basis,
        content_id: *target,
        domain_context: TOMBSTONE_DOMAIN.to_owned(),
        kind,
        locator: TypedLocator::parse_tagged(locator).unwrap(),
        namespace_id: NAMESPACE.to_owned(),
        observed_at: 2_000 + sequence,
        sequence,
        signer_id: SIGNER.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: "ed25519".to_owned(),
        tenant_scope: TENANT.to_owned(),
    };
    LocationTombstoneV1::sign(body, key).unwrap()
}

fn access_class_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("public"),
        Just("scope"),
        Just("stored_unverified"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Adding arbitrary `scope` and `stored_unverified` entries must never alter any
    /// output seen by anonymous (including `public_visible`) or foreign-scope callers.
    #[test]
    fn prop_unauthorized_insertions_zero_leakage(
        public_items in prop::collection::vec((0u8..4u8, 0u8..4u8), 0..=4),
        private_items in prop::collection::vec((0u8..4u8, 4u8..8u8, any::<bool>()), 1..=6),
    ) {
        let key = signing_key();
        let pub_assertions: Vec<(ContentId, String, &'static str)> = public_items
            .iter()
            .map(|&(c, l)| (content_id_for(c), locator_str(l), "public"))
            .collect();

        let snap1 = build_snapshot(0, None, &pub_assertions, &key);
        let snap1_id = snap1.snapshot_id().unwrap();

        let mut base_index = LocationIndex::new(NAMESPACE, TENANT).unwrap();
        base_index.apply_snapshot(&snap1, &ProfileDispatch::default()).unwrap();

        let mut extended_index = LocationIndex::new(NAMESPACE, TENANT).unwrap();
        extended_index.apply_snapshot(&snap1, &ProfileDispatch::default()).unwrap();
        let priv_assertions: Vec<(ContentId, String, &'static str)> = private_items
            .iter()
            .map(|&(c, l, unverified)| {
                let cls = if unverified { "stored_unverified" } else { "scope" };
                (content_id_for(c), locator_str(l), cls)
            })
            .collect();
        let snap2 = build_snapshot(1, Some(snap1_id), &priv_assertions, &key);
        extended_index.apply_snapshot(&snap2, &ProfileDispatch::default()).unwrap();

        let external_callers = [
            ScopeAuthorization::anonymous(),
            ScopeAuthorization::anonymous().with_public_visible(true),
            ScopeAuthorization::for_scope("ns/other", TENANT).unwrap(),
            ScopeAuthorization::for_scope(NAMESPACE, "tenant/other").unwrap(),
        ];

        for caller in &external_callers {
            let v_base = caller.view(&base_index);
            let v_ext = caller.view(&extended_index);
            prop_assert_eq!(v_base.visible_len(), v_ext.visible_len());
            prop_assert_eq!(v_base.projection().len(), v_ext.projection().len());
            for c in 0u8..4u8 {
                let cid = content_id_for(c);
                prop_assert_eq!(v_base.candidate_count(&cid), v_ext.candidate_count(&cid));
                for l in 0u8..8u8 {
                    let loc = TypedLocator::parse_tagged(&locator_str(l)).unwrap();
                    prop_assert_eq!(v_base.acknowledge(&cid, &loc), v_ext.acknowledge(&cid, &loc));
                    prop_assert_eq!(
                        v_base.acknowledge_external(&cid, &loc),
                        v_ext.acknowledge_external(&cid, &loc)
                    );
                }
            }
        }
    }

    /// `acknowledge_external` must return `VerifiedPresent` iff `acknowledge` returns
    /// `VerifiedPresent`, coalescing `NotPresent` and `Indeterminate` into `NotVerifiedPresent`.
    #[test]
    fn prop_acknowledge_external_coalesces_non_verified(
        items in prop::collection::vec((0u8..3u8, 0u8..3u8, access_class_strategy()), 1..=6),
        tombstone_delete in any::<bool>(),
        unverified_grant in any::<bool>(),
    ) {
        let key = signing_key();
        let assertions: Vec<(ContentId, String, &'static str)> = items
            .iter()
            .map(|&(c, l, cls)| (content_id_for(c), locator_str(l), cls))
            .collect();
        let snap = build_snapshot(0, None, &assertions, &key);
        let mut index = LocationIndex::new(NAMESPACE, TENANT).unwrap();
        index.apply_snapshot(&snap, &ProfileDispatch::default()).unwrap();

        if let Some((c, loc, _)) = assertions.first() {
            let kind = if tombstone_delete {
                TombstoneKind::Delete
            } else {
                TombstoneKind::Stale
            };
            let tomb = build_tombstone(0, 1, kind, c, loc, &key);
            index.apply_tombstone(&tomb).unwrap();
        }

        let auth = ScopeAuthorization::for_scope(NAMESPACE, TENANT)
            .unwrap()
            .with_unverified_visible(unverified_grant);
        let view = auth.view(&index);

        prop_assert_eq!(view.projection().len(), view.visible_len());
        for c in 0u8..3u8 {
            let cid = content_id_for(c);
            for l in 0u8..3u8 {
                let loc = TypedLocator::parse_tagged(&locator_str(l)).unwrap();
                let internal = view.acknowledge(&cid, &loc);
                let external = view.acknowledge_external(&cid, &loc);
                match internal {
                    AckResult::VerifiedPresent => {
                        prop_assert_eq!(external, ExternalAck::VerifiedPresent);
                    }
                    AckResult::NotPresent | AckResult::Indeterminate => {
                        prop_assert_eq!(external, ExternalAck::NotVerifiedPresent);
                    }
                }
            }
        }
    }

    /// A `Delete` tombstone irreversibly retires a location (a later `Stale` tombstone
    /// never resurrects it), tombstone-created entries remain scope-private, and the
    /// index round-trips losslessly through `encode`/`decode`.
    #[test]
    fn prop_tombstone_delete_irreversible_and_roundtrip(
        content_byte in 0u8..5u8,
        loc_byte in 0u8..5u8,
        pre_existing in any::<bool>(),
        follow_with_stale in any::<bool>(),
    ) {
        let key = signing_key();
        let cid = content_id_for(content_byte);
        let loc_s = locator_str(loc_byte);
        let loc = TypedLocator::parse_tagged(&loc_s).unwrap();

        let mut index = LocationIndex::new(NAMESPACE, TENANT).unwrap();
        let initial_assertions: Vec<(ContentId, String, &'static str)> = if pre_existing {
            vec![(cid, loc_s.clone(), "public")]
        } else {
            Vec::new()
        };
        let snap = build_snapshot(0, None, &initial_assertions, &key);
        index.apply_snapshot(&snap, &ProfileDispatch::default()).unwrap();

        let del = build_tombstone(0, 1, TombstoneKind::Delete, &cid, &loc_s, &key);
        index.apply_tombstone(&del).unwrap();

        if follow_with_stale {
            let stale = build_tombstone(0, 2, TombstoneKind::Stale, &cid, &loc_s, &key);
            index.apply_tombstone(&stale).unwrap();
        }

        let owner = ScopeAuthorization::for_scope(NAMESPACE, TENANT).unwrap();
        let owner_view = owner.view(&index);
        let entry = owner_view.entry(&cid, &loc).unwrap();
        prop_assert_eq!(entry.state, LocationState::Deleted);
        prop_assert_eq!(owner_view.acknowledge(&cid, &loc), AckResult::NotPresent);

        if !pre_existing {
            let pub_anon = ScopeAuthorization::anonymous().with_public_visible(true);
            prop_assert!(pub_anon.view(&index).entry(&cid, &loc).is_none());
        }

        let encoded = index.encode().unwrap();
        let decoded = LocationIndex::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.len(), index.len());
        prop_assert_eq!(
            owner.view(&decoded).projection(),
            owner_view.projection()
        );
    }
}
