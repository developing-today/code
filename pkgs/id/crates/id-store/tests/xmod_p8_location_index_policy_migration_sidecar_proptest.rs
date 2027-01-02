// ABI.md drift audit (2027-01-02T11:31:18Z / 2027-01-02T05:31:18-0600, model: Gemini):
// Audited against ABI.md and Roc platform bindings at base fc61545d9122b341d319774087311396814550d7.
// Finding: Pure Rust host-side cross-module proptest (location_index/policy/migration/sidecar, Phase 8 #4405); zero FFI/ABI symbols and zero drift.
// Refs #20792, #20785.
//! Cross-module property-based tests for `location_index`, `location_policy`,
//! `migration_record`, `sidecar_migration`, and `sidecar_snapshot`
//! (Phase 8 completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::location_index::{
    AccessClass, LocationIndex, LocationIndexError, LocationState, MAX_LABEL_BYTES, TombstoneKind,
};
use id_store::location_policy::ScopeAuthorization;
use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaTag, LegacySourceView, legacy_source_digest, parse_legacy,
};
use id_store::sidecar_snapshot::{
    HEAD_DOMAIN, HEAD_FILE_NAME, RECORD_VERSION, SidecarBodyV1, SidecarEnvelopeV1, SidecarHeadV1,
    decode_view, encode_view, snapshot_file_name,
};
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
        Just(LocationState::Unverified),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
    ]
}

fn tombstone_kind_strategy() -> impl Strategy<Value = TombstoneKind> {
    prop_oneof![Just(TombstoneKind::Stale), Just(TombstoneKind::Delete)]
}

fn property_outcome_strategy() -> impl Strategy<Value = PropertyOutcome> {
    prop_oneof![
        Just(PropertyOutcome::Preserved),
        Just(PropertyOutcome::Lost),
        Just(PropertyOutcome::Unsupported),
        Just(PropertyOutcome::Unknown),
    ]
}

proptest! {
    #[test]
    fn prop_location_index_tokens_bounds_and_policy_authorization(
        ns in "[a-z][a-z0-9/_-]{1,24}",
        tenant in "[a-z][a-z0-9/_-]{1,24}",
        cls in access_class_strategy(),
        state in location_state_strategy(),
        tkind in tombstone_kind_strategy(),
        pub_vis in any::<bool>(),
        unver_vis in any::<bool>(),
    ) {
        prop_assert_eq!(AccessClass::from_token(cls.token()).unwrap(), cls);
        prop_assert_eq!(LocationState::from_token(state.token()).unwrap(), state);
        prop_assert_eq!(TombstoneKind::from_token(tkind.token()).unwrap(), tkind);

        // Empty and oversized labels are rejected by both LocationIndex and ScopeAuthorization.
        let oversized = "x".repeat(MAX_LABEL_BYTES + 1);
        prop_assert!(matches!(
            LocationIndex::new("", &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        ), "assertion failed");
        prop_assert!(matches!(
            LocationIndex::new(&oversized, &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        ), "assertion failed");
        prop_assert!(matches!(
            ScopeAuthorization::for_scope(&ns, ""),
            Err(LocationIndexError::Field { field: "tenant_scope", .. })
        ), "assertion failed");
        prop_assert!(matches!(
            ScopeAuthorization::for_scope(&ns, &oversized),
            Err(LocationIndexError::Field { field: "tenant_scope", .. })
        ), "assertion failed");

        // Valid index round-trips through canonical CBOR encode/decode.
        let index = LocationIndex::new(&ns, &tenant).unwrap();
        let encoded = index.encode().unwrap();
        let decoded = LocationIndex::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.namespace_id(), ns.as_str());
        prop_assert_eq!(decoded.tenant_scope(), tenant.as_str());
        prop_assert!(decoded.is_empty(), "assertion failed");
        prop_assert_eq!(decoded.len(), 0);

        // ScopeAuthorization flags and authorized empty view invariants.
        let auth = ScopeAuthorization::for_scope(&ns, &tenant)
            .unwrap()
            .with_public_visible(pub_vis)
            .with_unverified_visible(unver_vis);
        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert_eq!(auth.public_visible(), pub_vis);
        prop_assert_eq!(auth.unverified_visible(), unver_vis);

        let view = auth.view(&decoded);
        prop_assert!(view.is_visibly_empty(), "assertion failed");
        prop_assert_eq!(view.visible_len(), 0);
        prop_assert!(view.projection().is_empty(), "assertion failed");

        let anon = ScopeAuthorization::anonymous().with_public_visible(pub_vis);
        prop_assert_eq!(anon.namespace_id(), "");
        prop_assert_eq!(anon.tenant_scope(), "");
        prop_assert_eq!(anon.public_visible(), pub_vis);
        prop_assert!(anon.view(&decoded).is_visibly_empty(), "assertion failed");
    }

    #[test]
    fn prop_migration_record_validation_redaction_and_json_roundtrip(
        orig in prop::collection::vec(any::<u8>(), 0..=64),
        res in prop::collection::vec(any::<u8>(), 0..=64),
        authorized in any::<bool>(),
        outcome_a in property_outcome_strategy(),
        outcome_b in property_outcome_strategy(),
        ts in -1_000_000i64..=2_000_000_000i64,
    ) {
        prop_assert_eq!(digest_hex(&orig).len(), 64);
        prop_assert_eq!(
            digest_hex(&orig),
            hex::encode(blake3::hash(&orig).as_bytes())
        );

        let mut priv_fields = BTreeMap::new();
        priv_fields.insert("secret".to_owned(), "classified".to_owned());
        let src_ref = SourceReference {
            source_id: "src-001".to_owned(),
            authorized,
            title: Some("Private Note".to_owned()),
            private_fields: priv_fields,
        };
        let rview = src_ref.reader_view();
        prop_assert_eq!(&rview.source_id, "src-001");
        if authorized {
            prop_assert_eq!(rview.title.as_deref(), Some("Private Note"));
            prop_assert_eq!(rview.private_fields.get("secret").map(String::as_str), Some("classified"));
        } else {
            prop_assert_eq!(rview.title, None);
            prop_assert!(rview.private_fields.is_empty(), "assertion failed");
        }

        // Unsorted properties are deterministically sorted by name in MigrationRecord::new.
        let props = vec![
            PropertyRecord {
                name: "z_prop".to_owned(),
                outcome: outcome_b,
                evidence: "checked z".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            },
            PropertyRecord {
                name: "a_prop".to_owned(),
                outcome: outcome_a,
                evidence: "checked a".to_owned(),
                source_value_digest: None,
                result_value_digest: None,
            },
        ];

        let mut rec = MigrationRecord::new(
            "rec-1".to_owned(),
            orig,
            res,
            "profile-v1".to_owned(),
            "profile-v2".to_owned(),
            "conv".to_owned(),
            "1.0.0".to_owned(),
            BTreeMap::new(),
            ts,
            props,
            src_ref,
        )
        .unwrap();

        prop_assert_eq!(rec.properties[0].name.as_str(), "a_prop");
        prop_assert_eq!(rec.properties[1].name.as_str(), "z_prop");
        prop_assert!(rec.traces_result(&rec.result_digest), "assertion failed");

        let cmp = rec.compare_normalized(&rec);
        prop_assert!(cmp.equivalent, "assertion failed");
        prop_assert!(cmp.profiles_match, "assertion failed");
        prop_assert!(cmp.differences.is_empty(), "assertion failed");

        let json = serde_json::to_string(&rec).unwrap();
        let rt: MigrationRecord = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&rt, &rec);

        // Tampering with result_digest fails validate() with DigestMismatch.
        rec.result_digest = "0".repeat(64);
        if rec.result_digest != digest_hex(&rec.result_bytes) {
            prop_assert_eq!(
                rec.validate(),
                Err(MigrationRecordError::DigestMismatch("result"))
            );
        }
    }

    #[test]
    fn prop_sidecar_snapshot_and_legacy_source_view_roundtrip(
        subject in "[a-z][a-z0-9_-]{1,16}",
        tag_key in "[a-z][a-z0-9_-]{1,12}",
        tag_val in "[a-zA-Z0-9 _-]{1,24}",
        created_at in 1u64..=1_000_000,
        delta in 0u64..=10_000,
        key_seed in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(RECORD_VERSION, 1);
        prop_assert_eq!(HEAD_DOMAIN, "id.sidecar-head/v1");
        prop_assert_eq!(HEAD_FILE_NAME, "hash.metadata");

        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: subject.clone(),
                key: tag_key.clone(),
                value: Some(tag_val.clone()),
                link: None,
                created_at,
                modified_at: created_at + delta,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let digest = legacy_source_digest(&bytes);
        prop_assert_eq!(digest, *blake3::hash(&bytes).as_bytes());
        prop_assert_eq!(parse_legacy(&bytes).unwrap(), doc);

        // Double-read consistency and attested digest verification.
        let src_view = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        prop_assert_eq!(src_view.source_digest(), digest);
        let mut altered = bytes.clone();
        altered.push(b' ');
        prop_assert!(LegacySourceView::from_double_read(&bytes, &altered).is_err(), "assertion failed");

        let attested = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(attested.doc(), src_view.doc());
        let mut bad_digest = digest;
        bad_digest[0] ^= 0xff;
        prop_assert!(LegacySourceView::attested(&bytes, &bad_digest).is_err(), "assertion failed");

        // Encode/decode view + signed SidecarEnvelopeV1 + SidecarHeadV1 genesis round-trip.
        let mut view_map = BTreeMap::new();
        view_map.insert(tag_key, Value::Text(tag_val));
        let payload = encode_view(&view_map).unwrap();
        prop_assert_eq!(decode_view(&payload).unwrap(), view_map);

        let signing_key = SigningKey::from_bytes(&key_seed);
        let subject_cid = ContentId::of_bytes(HashProfile::RawBlake3_256, subject.as_bytes()).unwrap();
        let body = SidecarBodyV1::for_payload(
            subject_cid,
            "ns/p8".to_owned(),
            "tenant/p8".to_owned(),
            0,
            None,
            created_at,
            "id.sidecar/v1".to_owned(),
            "signer-p8".to_owned(),
            signing_key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .unwrap();

        let env = SidecarEnvelopeV1::sign(body, payload, &signing_key).unwrap();
        env.verify(&ProfileDispatch::default()).unwrap();
        let env_bytes = env.canonical_bytes().unwrap();
        let env_rt = SidecarEnvelopeV1::decode(&env_bytes).unwrap();
        prop_assert_eq!(&env_rt, &env);

        let snap_id = env.snapshot_id().unwrap();
        prop_assert!(!snapshot_file_name(&snap_id).is_empty(), "assertion failed");

        let head = SidecarHeadV1::genesis(&env, &signing_key).unwrap();
        head.verify().unwrap();
        let head_bytes = head.canonical_bytes().unwrap();
        let head_rt = SidecarHeadV1::decode(&head_bytes).unwrap();
        prop_assert_eq!(head_rt, head);
    }
}
