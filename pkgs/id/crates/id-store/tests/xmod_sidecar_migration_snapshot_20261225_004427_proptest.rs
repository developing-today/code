//! Cross-module property-based tests for `id_store::sidecar_migration` and
//! `id_store::sidecar_snapshot` (2026-12-25T00:44:27Z audit batch).
//!
//! Covers:
//! 1. `LegacySourceView::from_double_read` and `LegacySourceView::attested`
//!    digest evidence, `InconsistentReads`, `DigestMismatch`, `InconsistentTag`
//!    (`created_at > modified_at`), and `SubjectAbsent` error-class invariants.
//! 2. `SidecarEnvelopeV1` and `SidecarHeadV1` Ed25519 signing, verification,
//!    canonical CBOR round-trips, `encode_view`/`decode_view`, deterministic
//!    `snapshot_file_name`, and signature-tamper detection (`BadSignature`).
//! 3. End-to-end `migrate` lifecycle: genesis publication (`Advanced`),
//!    exact-view idempotency (`AlreadyMigrated`), successor generation advance
//!    with parent linkage, and `StaleHead` compare-and-swap rejection.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use id_store::sidecar_snapshot::{
    SidecarBodyV1, SidecarEnvelopeV1, SidecarError, SidecarHeadV1, decode_view, encode_view,
    snapshot_file_name,
};
use proptest::prelude::*;

fn legacy_link_strategy() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop::option::of(prop_oneof![
        "[0-9a-f]{8,16}".prop_map(LegacyMetaLink::Hash),
        "[a-z0-9_./-]{1,16}".prop_map(LegacyMetaLink::Name),
    ])
}

fn legacy_tag_strategy(subject: String) -> impl Strategy<Value = LegacyMetaTag> {
    (
        "[a-z][a-z0-9_-]{0,12}",
        prop::option::of("[a-zA-Z0-9 _-]{0,20}"),
        legacy_link_strategy(),
        1_000_u64..100_000_u64,
        0_u64..5_000_u64,
    )
        .prop_map(move |(key, value, link, created_at, delta)| LegacyMetaTag {
            subject: subject.clone(),
            key,
            value,
            link,
            created_at,
            modified_at: created_at.saturating_add(delta),
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn legacy_source_view_evidence_and_error_classes(
        tags in prop::collection::vec(legacy_tag_strategy("doc-alpha.md".to_owned()), 1..=8),
        flip_idx in 0_usize..32_usize,
        bad_created in 2_000_u64..10_000_u64,
    ) {
        let doc = LegacyMetaDoc { version: 1, tags };
        let bytes = serde_json::to_vec(&doc)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;

        let parsed = parse_legacy(&bytes)
            .map_err(|err| TestCaseError::fail(format!("parse_legacy failed: {err}")))?;
        prop_assert_eq!(parsed, doc);

        let digest = legacy_source_digest(&bytes);
        let double_read = LegacySourceView::from_double_read(&bytes, &bytes)
            .map_err(|err| TestCaseError::fail(format!("from_double_read failed: {err}")))?;
        prop_assert_eq!(double_read.source_digest(), digest);

        let mut mutated = bytes.clone();
        mutated.push(b' ');
        let mismatch_reads = LegacySourceView::from_double_read(&bytes, &mutated);
        prop_assert!(matches!(
            mismatch_reads,
            Err(MigrationError::InconsistentReads { .. })
        ), "expected InconsistentReads");
        if let Err(err) = mismatch_reads {
            prop_assert_eq!(err.class(), "inconsistent_source");
        }

        let attested = LegacySourceView::attested(&bytes, &digest)
            .map_err(|err| TestCaseError::fail(format!("attested failed: {err}")))?;
        prop_assert_eq!(attested.source_digest(), digest);

        let mut bad_digest = digest;
        bad_digest[flip_idx] ^= 0x01;
        let bad_att = LegacySourceView::attested(&bytes, &bad_digest);
        prop_assert!(matches!(bad_att, Err(MigrationError::DigestMismatch { .. })), "expected DigestMismatch");
        if let Err(err) = bad_att {
            prop_assert_eq!(err.class(), "digest_mismatch");
        }

        let missing_subj = double_read.subject_view("absent-subject.md");
        prop_assert!(matches!(
            missing_subj,
            Err(MigrationError::SubjectAbsent { .. })
        ), "expected SubjectAbsent");
        if let Err(err) = missing_subj {
            prop_assert_eq!(err.class(), "subject_absent");
        }

        let bad_doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: "doc-alpha.md".to_owned(),
                key: "k".to_owned(),
                value: None,
                link: None,
                created_at: bad_created,
                modified_at: bad_created - 1,
            }],
        };
        let bad_bytes = serde_json::to_vec(&bad_doc)
            .map_err(|err| TestCaseError::fail(format!("bad json encode failed: {err}")))?;
        let bad_res = LegacySourceView::from_double_read(&bad_bytes, &bad_bytes);
        prop_assert!(matches!(
            bad_res,
            Err(MigrationError::InconsistentTag { .. })
        ), "expected InconsistentTag");
    }

    #[test]
    fn sidecar_envelope_and_head_roundtrip_and_tamper_detection(
        key_seed in 1_u8..=250_u8,
        subject_digest in prop::array::uniform32(any::<u8>()),
        entries in prop::collection::btree_map("[a-z][a-z0-9_]{0,10}", "[a-z0-9 _-]{0,16}", 0..=8),
        created_at in 1_000_u64..1_000_000_u64,
        flip_sig in 0_usize..64_usize,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let view: BTreeMap<String, Value> = entries
            .into_iter()
            .map(|(k, v)| (k, Value::Text(v)))
            .collect();
        let payload = encode_view(&view)
            .map_err(|err| TestCaseError::fail(format!("encode_view failed: {err}")))?;
        let decoded_view = decode_view(&payload)
            .map_err(|err| TestCaseError::fail(format!("decode_view failed: {err}")))?;
        prop_assert_eq!(decoded_view, view.clone());

        let body = SidecarBodyV1::for_payload(
            ContentId::new(HashProfile::RawBlake3_256, subject_digest),
            "ns/sidecar".to_owned(),
            "tenant/sidecar".to_owned(),
            0,
            None,
            created_at,
            "id.sidecar/v1".to_owned(),
            "signer-1".to_owned(),
            key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .map_err(|err| TestCaseError::fail(format!("for_payload failed: {err}")))?;

        let env = SidecarEnvelopeV1::sign(body, payload, &key)
            .map_err(|err| TestCaseError::fail(format!("sign env failed: {err}")))?;
        let dispatch = ProfileDispatch::default();
        prop_assert!(env.verify(&dispatch).is_ok());

        let env_bytes = env
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("env canonical_bytes failed: {err}")))?;
        let env_decoded = SidecarEnvelopeV1::decode(&env_bytes)
            .map_err(|err| TestCaseError::fail(format!("env decode failed: {err}")))?;
        prop_assert_eq!(env_decoded.clone(), env.clone());
        prop_assert_eq!(env_decoded.view(), Ok(view));

        let id1 = env
            .snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("snapshot_id failed: {err}")))?;
        let id2 = env_decoded
            .snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("decoded snapshot_id failed: {err}")))?;
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(snapshot_file_name(&id1), snapshot_file_name(&id2));

        let head = SidecarHeadV1::genesis(&env, &key)
            .map_err(|err| TestCaseError::fail(format!("genesis head failed: {err}")))?;
        prop_assert!(head.verify().is_ok());
        let head_bytes = head
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("head canonical_bytes failed: {err}")))?;
        let head_decoded = SidecarHeadV1::decode(&head_bytes)
            .map_err(|err| TestCaseError::fail(format!("head decode failed: {err}")))?;
        prop_assert_eq!(head_decoded, head);

        let mut tampered = env;
        tampered.signature[flip_sig] ^= 0x01;
        prop_assert_eq!(tampered.verify(&dispatch), Err(SidecarError::BadSignature));
    }

    #[test]
    fn cross_module_migrate_genesis_idempotency_and_successor_advance(
        key_seed in 1_u8..=250_u8,
        subject_digest in prop::array::uniform32(any::<u8>()),
        initial_tags in prop::collection::vec(legacy_tag_strategy("note.md".to_owned()), 1..=5),
        extra_val in "[a-z0-9]{1,12}",
        created_at in 10_000_u64..500_000_u64,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let dispatch = ProfileDispatch::default();

        let doc_v1 = LegacyMetaDoc {
            version: 1,
            tags: initial_tags.clone(),
        };
        let bytes_v1 = serde_json::to_vec(&doc_v1)
            .map_err(|err| TestCaseError::fail(format!("v1 json encode failed: {err}")))?;
        let source_v1 = LegacySourceView::from_double_read(&bytes_v1, &bytes_v1)
            .map_err(|err| TestCaseError::fail(format!("v1 source failed: {err}")))?;

        let params = MigrationParams {
            subject_content_id: ContentId::new(HashProfile::RawBlake3_256, subject_digest),
            namespace_id: "ns/mig".to_owned(),
            tenant_scope: "tenant/mig".to_owned(),
            domain_context: "id.sidecar/v1".to_owned(),
            signer_id: "migrator-1".to_owned(),
            payload_profile: HashProfile::RawBlake3_256,
            created_at,
        };

        let out1 = migrate(&source_v1, "note.md", &params, None, &key)
            .map_err(|err| TestCaseError::fail(format!("genesis migrate failed: {err}")))?;
        let (snap1, head1) = match out1 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(source_digest, legacy_source_digest(&bytes_v1));
                prop_assert_eq!(head.generation, 0);
                prop_assert!(snapshot.verify(&dispatch).is_ok());
                prop_assert!(head.verify().is_ok());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail(
                    "genesis migration must return Advanced".to_owned(),
                ));
            }
        };

        // Re-migrating the exact same view must be idempotent (AlreadyMigrated).
        let out_idem = migrate(&source_v1, "note.md", &params, Some((&head1, &snap1)), &key)
            .map_err(|err| TestCaseError::fail(format!("idempotent migrate failed: {err}")))?;
        let snap1_id = snap1
            .snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("snap1 id failed: {err}")))?;
        match out_idem {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head1.clone());
                prop_assert_eq!(snapshot_id, snap1_id);
                prop_assert_eq!(source_digest, legacy_source_digest(&bytes_v1));
            }
            MigrationOutcome::Advanced { .. } => {
                return Err(TestCaseError::fail(
                    "identical view must return AlreadyMigrated".to_owned(),
                ));
            }
        }

        // Add a new distinct tag for v2 and advance the head by one generation.
        let mut tags_v2 = initial_tags;
        tags_v2.push(LegacyMetaTag {
            subject: "note.md".to_owned(),
            key: "z_migration_marker_v2".to_owned(),
            value: Some(extra_val),
            link: None,
            created_at: 2_000,
            modified_at: 2_500,
        });
        let doc_v2 = LegacyMetaDoc {
            version: 1,
            tags: tags_v2,
        };
        let bytes_v2 = serde_json::to_vec(&doc_v2)
            .map_err(|err| TestCaseError::fail(format!("v2 json encode failed: {err}")))?;
        let source_v2 = LegacySourceView::from_double_read(&bytes_v2, &bytes_v2)
            .map_err(|err| TestCaseError::fail(format!("v2 source failed: {err}")))?;

        let mut params_v2 = params;
        params_v2.created_at = created_at.saturating_add(1_000);
        let out2 = migrate(&source_v2, "note.md", &params_v2, Some((&head1, &snap1)), &key)
            .map_err(|err| TestCaseError::fail(format!("v2 migrate failed: {err}")))?;
        let (snap2, head2) = match out2 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(source_digest, legacy_source_digest(&bytes_v2));
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(snap1_id));
                prop_assert!(snapshot.verify(&dispatch).is_ok());
                prop_assert!(head.verify().is_ok());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail(
                    "changed view must return Advanced".to_owned(),
                ));
            }
        };

        // Offering a mismatched (head2, snap1) pair must fail with StaleHead.
        let stale = migrate(&source_v2, "note.md", &params_v2, Some((&head2, &snap1)), &key);
        prop_assert_eq!(stale, Err(MigrationError::Sidecar(SidecarError::StaleHead)));
        let _ = snap2;
    }
}
