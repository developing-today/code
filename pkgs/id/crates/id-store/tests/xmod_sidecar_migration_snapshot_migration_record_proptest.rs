//! Cross-module property-based integration tests for
//! `id_store::sidecar_migration`, `id_store::sidecar_snapshot`, and
//! `id_store::migration_record`.
//!
//! Covers:
//! 1. `sidecar_snapshot`: `encode_view`/`decode_view` roundtrip,
//!    `SidecarBodyV1::for_payload`, `SidecarEnvelopeV1::sign`/`verify`/
//!    `canonical_bytes`/`decode`, `SidecarHeadV1::genesis`/`advance`/`verify`,
//!    stale-head rejection, and wrong-key rejection.
//! 2. `sidecar_migration`: `parse_legacy`, `legacy_source_digest`,
//!    `LegacySourceView::from_double_read` & `attested` mismatch rejection,
//!    and `created_at > modified_at` validation rejection.
//! 3. `sidecar_migration::migrate`: genesis -> `Advanced`, identical
//!    re-migration -> `AlreadyMigrated` idempotence, and mutated source ->
//!    `Advanced` generation 1 with `parent_snapshot_id == Some(gen0_id)`.
//! 4. `migration_record`: `SourceReference::reader_view` authorization gating,
//!    `MigrationRecord::new`/`validate`/`traces_result`, tampered-byte
//!    `DigestMismatch`, and empty-field `EmptyField`.
//! 5. `migration_record::MigrationRecord::compare_normalized`: property-order
//!    permutation invariance, `claims_pixel_identity == false`, and exact
//!    `PropertyDifference` detection.
//! 6. Cross-module bridge: migrating a `LegacySourceView` via
//!    `sidecar_migration::migrate`, verifying the resulting `SidecarEnvelopeV1`
//!    and `SidecarHeadV1`, and recording a validated `MigrationRecord` whose
//!    `original_digest` matches `hex::encode(source_digest)` and whose
//!    `result_bytes` equals `snapshot.canonical_bytes()`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use id_store::sidecar_snapshot::{
    RECORD_VERSION, SidecarBodyV1, SidecarEnvelopeV1, SidecarError, SidecarHeadV1, decode_view,
    encode_view, snapshot_file_name,
};
use proptest::prelude::*;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "ns/audit";
const TENANT: &str = "tenant/audit";
const DOMAIN: &str = "id.sidecar/v1";
const SIGNER: &str = "audit-signer";

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn subject_id_from_bytes(bytes: &[u8]) -> ContentId {
    ContentId::new(PROFILE, *blake3::hash(bytes).as_bytes())
}

fn migration_params(subject_name: &str, created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: subject_id_from_bytes(subject_name.as_bytes()),
        namespace_id: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        domain_context: DOMAIN.to_owned(),
        signer_id: SIGNER.to_owned(),
        payload_profile: PROFILE,
        created_at,
    }
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_/-]{1,24}"
}

fn arb_outcome() -> impl Strategy<Value = PropertyOutcome> {
    prop_oneof![
        Just(PropertyOutcome::Preserved),
        Just(PropertyOutcome::Lost),
        Just(PropertyOutcome::Unsupported),
        Just(PropertyOutcome::Unknown),
    ]
}

fn build_legacy_doc(
    subject: &str,
    tag_key: &str,
    tag_value: &str,
    link_target: &str,
    created_at: u64,
    delta: u64,
) -> LegacyMetaDoc {
    let modified_at = created_at.saturating_add(delta);
    LegacyMetaDoc {
        version: 1,
        tags: vec![
            LegacyMetaTag {
                subject: subject.to_owned(),
                key: tag_key.to_owned(),
                value: Some(tag_value.to_owned()),
                link: None,
                created_at,
                modified_at,
            },
            LegacyMetaTag {
                subject: subject.to_owned(),
                key: "related".to_owned(),
                value: None,
                link: Some(LegacyMetaLink::Name(link_target.to_owned())),
                created_at,
                modified_at,
            },
        ],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn sidecar_snapshot_roundtrip_head_advance_and_rejections(
        seed in 1u8..=200u8,
        subject in arb_label(),
        k1 in arb_label(),
        v1 in arb_label(),
        v2 in arb_label(),
        created_at in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        prop_assume!(v1 != v2);
        let key = key_from_seed(seed);
        let other_key = key_from_seed(seed.wrapping_add(1));
        let subject_cid = subject_id_from_bytes(subject.as_bytes());
        let dispatch = ProfileDispatch::default();

        let mut view0 = BTreeMap::new();
        view0.insert(k1.clone(), Value::Text(v1));
        let payload0 = encode_view(&view0)
            .map_err(|e| TestCaseError::fail(format!("encode_view0: {e}")))?;
        let decoded_view0 = decode_view(&payload0)
            .map_err(|e| TestCaseError::fail(format!("decode_view0: {e}")))?;
        prop_assert_eq!(decoded_view0, view0);

        let body0 = SidecarBodyV1::for_payload(
            subject_cid,
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            0,
            None,
            created_at,
            DOMAIN.to_owned(),
            SIGNER.to_owned(),
            key.verifying_key().to_bytes(),
            PROFILE,
            &payload0,
        )
        .map_err(|e| TestCaseError::fail(format!("body0: {e}")))?;

        // Wrong key must be rejected by SidecarEnvelopeV1::sign.
        let wrong_sign = SidecarEnvelopeV1::sign(body0.clone(), payload0.clone(), &other_key);
        prop_assert!(matches!(wrong_sign, Err(SidecarError::KeyMismatch)), "assertion failed");

        let env0 = SidecarEnvelopeV1::sign(body0, payload0, &key)
            .map_err(|e| TestCaseError::fail(format!("sign0: {e}")))?;
        env0.verify(&dispatch)
            .map_err(|e| TestCaseError::fail(format!("verify0: {e}")))?;
        let env0_bytes = env0
            .canonical_bytes()
            .map_err(|e| TestCaseError::fail(format!("canonical0: {e}")))?;
        let env0_rt = SidecarEnvelopeV1::decode(&env0_bytes)
            .map_err(|e| TestCaseError::fail(format!("decode0: {e}")))?;
        prop_assert_eq!(&env0_rt, &env0);

        let snap0_id = env0
            .snapshot_id()
            .map_err(|e| TestCaseError::fail(format!("snap0_id: {e}")))?;
        prop_assert!(snapshot_file_name(&snap0_id).ends_with(".metadata"), "assertion failed");

        let head0 = SidecarHeadV1::genesis(&env0, &key)
            .map_err(|e| TestCaseError::fail(format!("genesis: {e}")))?;
        head0.verify()
            .map_err(|e| TestCaseError::fail(format!("head0 verify: {e}")))?;
        prop_assert_eq!(head0.generation, 0);
        prop_assert_eq!(RECORD_VERSION, 1);

        let head0_bytes = head0
            .canonical_bytes()
            .map_err(|e| TestCaseError::fail(format!("head0 canonical: {e}")))?;
        let head0_rt = SidecarHeadV1::decode(&head0_bytes)
            .map_err(|e| TestCaseError::fail(format!("head0 decode: {e}")))?;
        prop_assert_eq!(&head0_rt, &head0);

        let mut view1 = BTreeMap::new();
        view1.insert(k1, Value::Text(v2));
        let payload1 = encode_view(&view1)
            .map_err(|e| TestCaseError::fail(format!("encode_view1: {e}")))?;
        let body1 = SidecarBodyV1::for_payload(
            subject_cid,
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            1,
            Some(snap0_id),
            created_at.saturating_add(10),
            DOMAIN.to_owned(),
            SIGNER.to_owned(),
            key.verifying_key().to_bytes(),
            PROFILE,
            &payload1,
        )
        .map_err(|e| TestCaseError::fail(format!("body1: {e}")))?;
        let env1 = SidecarEnvelopeV1::sign(body1, payload1, &key)
            .map_err(|e| TestCaseError::fail(format!("sign1: {e}")))?;

        let head1 = head0
            .advance(&env0, &env1, &key)
            .map_err(|e| TestCaseError::fail(format!("advance: {e}")))?;
        head1.verify()
            .map_err(|e| TestCaseError::fail(format!("head1 verify: {e}")))?;
        prop_assert_eq!(head1.generation, 1);

        // Re-using stale env0 against head1 must fail with StaleHead.
        let stale = head1.advance(&env0, &env1, &key);
        prop_assert!(matches!(stale, Err(SidecarError::StaleHead)), "assertion failed");
    }

    #[test]
    fn sidecar_migration_source_view_attestation_and_validation(
        subject in arb_label(),
        tag_key in arb_label(),
        tag_value in arb_label(),
        link_target in arb_label(),
        created_at in 1_700_000_000u64..1_800_000_000u64,
        delta in 0u64..10_000u64,
    ) {
        let doc = build_legacy_doc(&subject, &tag_key, &tag_value, &link_target, created_at, delta);
        let bytes = serde_json::to_vec(&doc)
            .map_err(|e| TestCaseError::fail(format!("json encode: {e}")))?;
        let parsed = parse_legacy(&bytes)
            .map_err(|e| TestCaseError::fail(format!("parse_legacy: {e}")))?;
        prop_assert_eq!(&parsed, &doc);

        let digest = legacy_source_digest(&bytes);
        let view_double = LegacySourceView::from_double_read(&bytes, &bytes)
            .map_err(|e| TestCaseError::fail(format!("double_read: {e}")))?;
        prop_assert_eq!(view_double.source_digest(), digest);
        prop_assert_eq!(view_double.doc(), &doc);

        let view_attested = LegacySourceView::attested(&bytes, &digest)
            .map_err(|e| TestCaseError::fail(format!("attested: {e}")))?;
        prop_assert_eq!(view_attested.source_digest(), digest);

        // Mutated second read must be rejected.
        let mut altered = bytes.clone();
        altered.push(b' ');
        let mismatch_double = LegacySourceView::from_double_read(&bytes, &altered);
        prop_assert!(mismatch_double.is_err(), "assertion failed");

        // Wrong expected digest must be rejected.
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0xff;
        let mismatch_attested = LegacySourceView::attested(&bytes, &wrong_digest);
        prop_assert!(mismatch_attested.is_err(), "assertion failed");

        // created_at > modified_at must fail validation.
        let invalid_doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject,
                key: tag_key,
                value: Some(tag_value),
                link: None,
                created_at: created_at.saturating_add(5),
                modified_at: created_at,
            }],
        };
        let invalid_bytes = serde_json::to_vec(&invalid_doc)
            .map_err(|e| TestCaseError::fail(format!("invalid json: {e}")))?;
        let invalid_res = LegacySourceView::from_double_read(&invalid_bytes, &invalid_bytes);
        prop_assert!(matches!(invalid_res, Err(MigrationError::InconsistentTag { .. })), "assertion failed");
    }

    #[test]
    fn sidecar_migration_genesis_idempotence_and_successor_chain(
        seed in 1u8..=200u8,
        subject in arb_label(),
        tag_key in arb_label(),
        v1 in arb_label(),
        v2 in arb_label(),
        link_target in arb_label(),
        created_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        prop_assume!(v1 != v2);
        let key = key_from_seed(seed);
        let params = migration_params(&subject, created_at.saturating_mul(1_000));

        let doc1 = build_legacy_doc(&subject, &tag_key, &v1, &link_target, created_at, 10);
        let bytes1 = serde_json::to_vec(&doc1)
            .map_err(|e| TestCaseError::fail(format!("json1: {e}")))?;
        let src1 = LegacySourceView::from_double_read(&bytes1, &bytes1)
            .map_err(|e| TestCaseError::fail(format!("src1: {e}")))?;

        // Genesis migration -> Advanced at generation 0.
        let out0 = migrate(&src1, &subject, &params, None, &key)
            .map_err(|e| TestCaseError::fail(format!("migrate0: {e}")))?;
        let (snap0, head0, digest0) = match out0 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => (snapshot, head, source_digest),
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail("genesis must return Advanced"));
            }
        };
        prop_assert_eq!(head0.generation, 0);
        prop_assert_eq!(snap0.body.parent_snapshot_id, None);
        prop_assert_eq!(digest0, legacy_source_digest(&bytes1));

        // Identical re-migration -> AlreadyMigrated (idempotent).
        let snap0_id = snap0
            .snapshot_id()
            .map_err(|e| TestCaseError::fail(format!("snap0_id: {e}")))?;
        let out_idem = migrate(&src1, &subject, &params, Some((&head0, &snap0)), &key)
            .map_err(|e| TestCaseError::fail(format!("migrate idem: {e}")))?;
        match out_idem {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head0.clone());
                prop_assert_eq!(snapshot_id, snap0_id);
                prop_assert_eq!(source_digest, digest0);
            }
            MigrationOutcome::Advanced { .. } => {
                return Err(TestCaseError::fail("identical source must return AlreadyMigrated"));
            }
        }

        // Mutated source -> Advanced at generation 1 with parent == Some(snap0_id).
        let doc2 = build_legacy_doc(&subject, &tag_key, &v2, &link_target, created_at, 20);
        let bytes2 = serde_json::to_vec(&doc2)
            .map_err(|e| TestCaseError::fail(format!("json2: {e}")))?;
        let src2 = LegacySourceView::from_double_read(&bytes2, &bytes2)
            .map_err(|e| TestCaseError::fail(format!("src2: {e}")))?;

        let out1 = migrate(&src2, &subject, &params, Some((&head0, &snap0)), &key)
            .map_err(|e| TestCaseError::fail(format!("migrate1: {e}")))?;
        match out1 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(snap0_id));
                prop_assert_eq!(source_digest, legacy_source_digest(&bytes2));
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail("mutated source must return Advanced"));
            }
        }
    }

    #[test]
    fn migration_record_authorization_gating_and_validation_invariants(
        record_id in arb_label(),
        orig_bytes in proptest::collection::vec(any::<u8>(), 1..64),
        res_bytes in proptest::collection::vec(any::<u8>(), 1..64),
        prop_name in arb_label(),
        outcome in arb_outcome(),
        source_id in arb_label(),
        title in arb_label(),
        priv_key in arb_label(),
        priv_val in arb_label(),
        authorized in any::<bool>(),
    ) {
        let mut private_fields = BTreeMap::new();
        private_fields.insert(priv_key.clone(), priv_val.clone());

        let source = SourceReference {
            source_id: source_id.clone(),
            authorized,
            title: Some(title.clone()),
            private_fields,
        };
        let reader_view = source.reader_view();
        prop_assert_eq!(&reader_view.source_id, &source_id);
        if authorized {
            prop_assert_eq!(reader_view.title.as_deref(), Some(title.as_str()));
            prop_assert_eq!(reader_view.private_fields.get(&priv_key).map(String::as_str), Some(priv_val.as_str()));
        } else {
            prop_assert_eq!(reader_view.title, None);
            prop_assert!(reader_view.private_fields.is_empty(), "assertion failed");
        }

        let props = vec![PropertyRecord {
            name: prop_name,
            outcome,
            evidence: "verified-by-proptest".to_owned(),
            source_value_digest: Some(digest_hex(&orig_bytes)),
            result_value_digest: Some(digest_hex(&res_bytes)),
        }];

        let mut record = MigrationRecord::new(
            record_id,
            orig_bytes,
            res_bytes.clone(),
            "legacy-meta-v1".to_owned(),
            "sidecar-envelope-v1".to_owned(),
            "sidecar-migrator".to_owned(),
            "1.0.0".to_owned(),
            BTreeMap::new(),
            1_700_000_000,
            props.clone(),
            source.clone(),
        )
        .map_err(|e| TestCaseError::fail(format!("MigrationRecord::new: {e}")))?;

        record.validate()
            .map_err(|e| TestCaseError::fail(format!("validate: {e}")))?;
        prop_assert!(record.traces_result(&digest_hex(&res_bytes)), "assertion failed");
        prop_assert!(!record.traces_result("0000"), "assertion failed");

        // Tampering with retained bytes must fail validate() with DigestMismatch.
        record.result_bytes.push(0xAA);
        prop_assert!(matches!(
            record.validate(),
            Err(MigrationRecordError::DigestMismatch(_))
        ), "assertion failed");

        // Empty required field must fail with EmptyField.
        let empty_err = MigrationRecord::new(
            String::new(),
            vec![1],
            vec![2],
            "legacy-meta-v1".to_owned(),
            "sidecar-envelope-v1".to_owned(),
            "sidecar-migrator".to_owned(),
            "1.0.0".to_owned(),
            BTreeMap::new(),
            1_700_000_000,
            props,
            source,
        );
        prop_assert!(matches!(
            empty_err,
            Err(MigrationRecordError::EmptyField(_))
        ), "assertion failed");
    }

    #[test]
    fn migration_record_compare_normalized_permutation_and_diff(
        p1 in arb_label(),
        p2 in arb_label(),
        o1 in arb_outcome(),
        o2 in arb_outcome(),
        o2_alt in arb_outcome(),
    ) {
        prop_assume!(p1 != p2);
        prop_assume!(o2 != o2_alt);

        let src = SourceReference {
            source_id: "src-1".to_owned(),
            authorized: false,
            title: None,
            private_fields: BTreeMap::new(),
        };
        let mk_prop = |name: &str, outcome: PropertyOutcome| PropertyRecord {
            name: name.to_owned(),
            outcome,
            evidence: "ev".to_owned(),
            source_value_digest: None,
            result_value_digest: None,
        };

        let left = MigrationRecord::new(
            "rec-left".to_owned(),
            b"orig".to_vec(),
            b"res-a".to_vec(),
            "prof-src".to_owned(),
            "prof-dst".to_owned(),
            "conv".to_owned(),
            "1".to_owned(),
            BTreeMap::new(),
            1_700_000_000,
            vec![mk_prop(&p1, o1), mk_prop(&p2, o2)],
            src.clone(),
        )
        .map_err(|e| TestCaseError::fail(format!("left: {e}")))?;

        let right_reordered = MigrationRecord::new(
            "rec-right".to_owned(),
            b"orig".to_vec(),
            b"res-b".to_vec(),
            "prof-src".to_owned(),
            "prof-dst".to_owned(),
            "conv".to_owned(),
            "1".to_owned(),
            BTreeMap::new(),
            1_700_000_001,
            vec![mk_prop(&p2, o2), mk_prop(&p1, o1)],
            src.clone(),
        )
        .map_err(|e| TestCaseError::fail(format!("right_reordered: {e}")))?;

        let same_cmp = left.compare_normalized(&right_reordered);
        prop_assert!(same_cmp.equivalent, "assertion failed");
        prop_assert!(!same_cmp.claims_pixel_identity, "assertion failed");
        prop_assert!(same_cmp.profiles_match, "assertion failed");
        prop_assert!(same_cmp.differences.is_empty(), "assertion failed");
        prop_assert_eq!(left.normalized_semantics(), right_reordered.normalized_semantics());

        let right_diff = MigrationRecord::new(
            "rec-diff".to_owned(),
            b"orig".to_vec(),
            b"res-c".to_vec(),
            "prof-src".to_owned(),
            "prof-dst".to_owned(),
            "conv".to_owned(),
            "1".to_owned(),
            BTreeMap::new(),
            1_700_000_002,
            vec![mk_prop(&p1, o1), mk_prop(&p2, o2_alt)],
            src,
        )
        .map_err(|e| TestCaseError::fail(format!("right_diff: {e}")))?;

        let diff_cmp = left.compare_normalized(&right_diff);
        prop_assert!(!diff_cmp.equivalent, "assertion failed");
        prop_assert!(!diff_cmp.claims_pixel_identity, "assertion failed");
        prop_assert_eq!(diff_cmp.differences.len(), 1);
        prop_assert_eq!(&diff_cmp.differences[0].property, &p2);
        prop_assert_eq!(diff_cmp.differences[0].left, Some(o2));
        prop_assert_eq!(diff_cmp.differences[0].right, Some(o2_alt));
    }

    #[test]
    fn cross_module_legacy_to_sidecar_to_migration_record_bridge(
        seed in 1u8..=200u8,
        subject in arb_label(),
        tag_key in arb_label(),
        tag_value in arb_label(),
        link_target in arb_label(),
        created_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let key = key_from_seed(seed);
        let dispatch = ProfileDispatch::default();
        let doc = build_legacy_doc(&subject, &tag_key, &tag_value, &link_target, created_at, 30);
        let legacy_bytes = serde_json::to_vec(&doc)
            .map_err(|e| TestCaseError::fail(format!("legacy json: {e}")))?;
        let source_view = LegacySourceView::from_double_read(&legacy_bytes, &legacy_bytes)
            .map_err(|e| TestCaseError::fail(format!("source_view: {e}")))?;
        let params = migration_params(&subject, created_at.saturating_mul(1_000));

        let outcome = migrate(&source_view, &subject, &params, None, &key)
            .map_err(|e| TestCaseError::fail(format!("migrate: {e}")))?;
        let (snapshot, head, source_digest) = match outcome {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => (snapshot, head, source_digest),
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail("expected Advanced on genesis bridge"));
            }
        };

        snapshot
            .verify(&dispatch)
            .map_err(|e| TestCaseError::fail(format!("snapshot verify: {e}")))?;
        head.verify()
            .map_err(|e| TestCaseError::fail(format!("head verify: {e}")))?;

        let result_bytes = snapshot
            .canonical_bytes()
            .map_err(|e| TestCaseError::fail(format!("canonical_bytes: {e}")))?;

        let mut parameters = BTreeMap::new();
        parameters.insert("namespace_id".to_owned(), NAMESPACE.to_owned());
        parameters.insert("tenant_scope".to_owned(), TENANT.to_owned());

        let record = MigrationRecord::new(
            format!("mig-{subject}"),
            legacy_bytes,
            result_bytes.clone(),
            "legacy-meta-v1".to_owned(),
            "sidecar-envelope-v1".to_owned(),
            "id_store::sidecar_migration::migrate".to_owned(),
            "1".to_owned(),
            parameters,
            i64::try_from(created_at)
                .map_err(|e| TestCaseError::fail(format!("ts conv: {e}")))?,
            vec![
                PropertyRecord {
                    name: tag_key,
                    outcome: PropertyOutcome::Preserved,
                    evidence: "sidecar-view-match".to_owned(),
                    source_value_digest: Some(hex::encode(source_digest)),
                    result_value_digest: Some(digest_hex(&result_bytes)),
                },
                PropertyRecord {
                    name: "related".to_owned(),
                    outcome: PropertyOutcome::Preserved,
                    evidence: "legacy-link-preserved".to_owned(),
                    source_value_digest: None,
                    result_value_digest: None,
                },
            ],
            SourceReference {
                source_id: subject,
                authorized: false,
                title: Some("redacted-unless-authorized".to_owned()),
                private_fields: BTreeMap::new(),
            },
        )
        .map_err(|e| TestCaseError::fail(format!("MigrationRecord::new: {e}")))?;

        record
            .validate()
            .map_err(|e| TestCaseError::fail(format!("record validate: {e}")))?;
        prop_assert_eq!(&record.original_digest, &hex::encode(source_digest));
        prop_assert!(record.traces_result(&digest_hex(&result_bytes)), "assertion failed");
        prop_assert_eq!(record.source.reader_view().title, None);
    }
}
