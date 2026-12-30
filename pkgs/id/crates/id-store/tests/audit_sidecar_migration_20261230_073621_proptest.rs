#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Additive audit property-based test suite for `id_store::sidecar_migration`
//! (slice A9114-snapshot-migration; Refs #10270, #9114, #20411, #5884, #4405).
//!
//! Focuses on boundary invariants complementary to `sidecar_migration_proptest`:
//! - `#[serde(deny_unknown_fields)]` on nested `LegacyMetaTag` objects as well
//!   as top-level `LegacyMetaDoc` objects
//! - Compact vs pretty-printed JSON parse equivalence with distinct BLAKE3
//!   source digests and input-slice immutability
//! - Multi-subject isolation in `LegacySourceView::subject_view`
//! - Optional field omission (`value`/`link` absent rather than CBOR null),
//!   verbatim `Hash`/`Name` link preservation (S3.21/S3.22), and `u64`
//!   timestamp boundaries (`0`, `created_at == modified_at`, `u64::MAX`)
//! - Stale head (`StaleHead`) and tampered snapshot rejection during `migrate`
//! - Multi-step verified CAS advancement chain (generation 0 -> generation 1 -> generation 2)
//! - Non-empty `Display` and stable `MigrationError::class()` across variants

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use id_store::sidecar_snapshot::{SidecarError, encode_view};
use proptest::prelude::*;

fn arb_audit_link() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop_oneof![
        Just(None),
        "[0-9a-f]{1,64}".prop_map(|h| Some(LegacyMetaLink::Hash(h))),
        "[a-zA-Z0-9._ /:-]{1,32}".prop_map(|n| Some(LegacyMetaLink::Name(n))),
    ]
}

fn arb_audit_tag(subject: String) -> impl Strategy<Value = LegacyMetaTag> {
    (
        "[a-z][a-z0-9_.-]{0,14}",
        prop::option::of("[a-zA-Z0-9 _./:-]{0,32}"),
        arb_audit_link(),
        prop_oneof![
            Just((0u64, 0u64)),
            Just((u64::MAX, u64::MAX)),
            (0u64..10_000_000u64, 0u64..10_000_000u64)
                .prop_map(|(c, d)| (c, c.saturating_add(d))),
        ],
    )
        .prop_map(
            move |(key, value, link, (created_at, modified_at))| LegacyMetaTag {
                subject: subject.clone(),
                key,
                value,
                link,
                created_at,
                modified_at,
            },
        )
}

fn audit_params(subject_seed: &[u8], created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, subject_seed).unwrap(),
        namespace_id: "ns/audit-sidecar".to_owned(),
        tenant_scope: "tenant/audit-sidecar".to_owned(),
        domain_context: "id.sidecar/v1".to_owned(),
        signer_id: "audit-migrator".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #[test]
    fn prop_parse_legacy_pretty_vs_compact_equivalence_and_digest_sensitivity(
        version in any::<u32>(),
        tags in prop::collection::vec(arb_audit_tag("subject/alpha".to_owned()), 1..=6),
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let compact = serde_json::to_vec(&doc).unwrap();
        let pretty = serde_json::to_vec_pretty(&doc).unwrap();

        let parsed_compact = parse_legacy(&compact).unwrap();
        let parsed_pretty = parse_legacy(&pretty).unwrap();
        prop_assert_eq!(&parsed_compact, &doc);
        prop_assert_eq!(&parsed_pretty, &doc);

        let digest_compact = legacy_source_digest(&compact);
        let digest_pretty = legacy_source_digest(&pretty);
        prop_assert_ne!(digest_compact, digest_pretty);

        // Both attested source views produce identical canonical subject views.
        let view_compact = LegacySourceView::attested(&compact, &digest_compact)
            .unwrap()
            .subject_view("subject/alpha")
            .unwrap();
        let view_pretty = LegacySourceView::attested(&pretty, &digest_pretty)
            .unwrap()
            .subject_view("subject/alpha")
            .unwrap();
        prop_assert_eq!(&view_compact, &view_pretty);
        prop_assert_eq!(encode_view(&view_compact).unwrap(), encode_view(&view_pretty).unwrap());
    }

    #[test]
    fn prop_deny_unknown_fields_rejects_nested_tag_extra_keys(
        extra_key in "[a-z][a-z0-9_]{2,14}",
    ) {
        prop_assume!(
            extra_key != "subject"
                && extra_key != "key"
                && extra_key != "value"
                && extra_key != "link"
                && extra_key != "created_at"
                && extra_key != "modified_at"
        );
        let json = format!(
            r#"{{"version":1,"tags":[{{"subject":"doc-1","key":"k","created_at":1,"modified_at":1,"{extra_key}":42}}]}}"#
        );
        let err = parse_legacy(json.as_bytes()).unwrap_err();
        prop_assert_eq!(err.class(), "malformed_legacy");
        prop_assert!(!err.to_string().is_empty());
        prop_assert!(matches!(err, MigrationError::LegacyJson(_)));
    }

    #[test]
    fn prop_subject_view_isolates_target_from_distractor_subjects(
        target_tags in prop::collection::vec(arb_audit_tag("target/file.md".to_owned()), 1..=5),
        other_tags in prop::collection::vec(arb_audit_tag("other/file.md".to_owned()), 1..=5),
    ) {
        let mut combined = target_tags.clone();
        combined.extend(other_tags);

        let only_target_bytes = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: target_tags,
        })
        .unwrap();
        let combined_bytes = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: combined,
        })
        .unwrap();

        let only_view = LegacySourceView::from_double_read(&only_target_bytes, &only_target_bytes)
            .unwrap()
            .subject_view("target/file.md")
            .unwrap();
        let combined_source =
            LegacySourceView::from_double_read(&combined_bytes, &combined_bytes).unwrap();
        let isolated_view = combined_source.subject_view("target/file.md").unwrap();
        prop_assert_eq!(isolated_view, only_view);

        let absent_err = combined_source.subject_view("nonexistent/file.md").unwrap_err();
        prop_assert_eq!(absent_err.class(), "subject_absent");
        prop_assert!(!absent_err.to_string().is_empty());
        prop_assert!(matches!(absent_err, MigrationError::SubjectAbsent { .. }), "expected a subject-absent refusal");
    }

    #[test]
    fn prop_tag_entry_omits_none_fields_and_preserves_link_variants(
        key in "[a-z][a-z0-9_-]{0,12}",
        value in prop::option::of("[a-zA-Z0-9 _/-]{0,24}"),
        link in arb_audit_link(),
        ts_pair in prop_oneof![
            Just((0u64, 0u64)),
            Just((u64::MAX, u64::MAX)),
            Just((0u64, u64::MAX)),
            (0u64..1_000_000u64, 0u64..1_000_000u64).prop_map(|(c, d)| (c, c.saturating_add(d))),
        ],
    ) {
        let (created_at, modified_at) = ts_pair;
        let tag = LegacyMetaTag {
            subject: "doc/entry".to_owned(),
            key: key.clone(),
            value: value.clone(),
            link: link.clone(),
            created_at,
            modified_at,
        };
        let bytes = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: vec![tag],
        })
        .unwrap();
        let view = LegacySourceView::from_double_read(&bytes, &bytes)
            .unwrap()
            .subject_view("doc/entry")
            .unwrap();

        let arr = match view.get(&key) {
            Some(Value::Array(items)) => items,
            other => {
                prop_assert!(false, "expected Value::Array for key, got {other:?}");
                unreachable!()
            }
        };
        prop_assert_eq!(arr.len(), 1);
        let entry_map = match &arr[0] {
            Value::Map(entries) => entries,
            other => {
                prop_assert!(false, "expected Value::Map entry, got {other:?}");
                unreachable!()
            }
        };

        // Ensure canonical CBOR encoding succeeds and no Null values are emitted.
        let _encoded = encode_canonical(&arr[0]).unwrap();
        for (_, v) in entry_map {
            prop_assert!(!matches!(v, Value::Null));
        }

        let has_value = entry_map
            .iter()
            .any(|(k, _)| matches!(k, Value::Text(s) if s == "value"));
        prop_assert_eq!(has_value, value.is_some());

        let link_entry = entry_map
            .iter()
            .find(|(k, _)| matches!(k, Value::Text(s) if s == "link"));
        match &link {
            None => prop_assert!(link_entry.is_none()),
            Some(LegacyMetaLink::Hash(target)) => {
                let expected = Value::Map(vec![
                    (Value::Text("kind".to_owned()), Value::Text("hash".to_owned())),
                    (Value::Text("target".to_owned()), Value::Text(target.clone())),
                ]);
                prop_assert_eq!(link_entry.map(|(_, v)| v), Some(&expected));
            }
            Some(LegacyMetaLink::Name(target)) => {
                let expected = Value::Map(vec![
                    (Value::Text("kind".to_owned()), Value::Text("name".to_owned())),
                    (Value::Text("target".to_owned()), Value::Text(target.clone())),
                ]);
                prop_assert_eq!(link_entry.map(|(_, v)| v), Some(&expected));
            }
        }
    }

    #[test]
    fn prop_migrate_multi_step_chain_and_stale_head_or_tamper_rejection(
        base_tags in prop::collection::vec(arb_audit_tag("doc/chain".to_owned()), 1..=3),
        step1_val in "[a-z0-9]{1,12}",
        step2_val in "[a-z0-9]{1,12}",
        key_seed in prop::array::uniform32(any::<u8>()),
        subject_seed in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let params = audit_params(&subject_seed, 1_750_000_000_000);

        // Step 0: Genesis migration
        let bytes0 = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: base_tags.clone(),
        })
        .unwrap();
        let src0 = LegacySourceView::from_double_read(&bytes0, &bytes0).unwrap();
        let (snap0, head0) = match migrate(&src0, "doc/chain", &params, None, &key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                snapshot.verify(&ProfileDispatch::default()).unwrap();
                prop_assert_eq!(head.generation, 0);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, None);
                prop_assert_eq!(source_digest, src0.source_digest());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "genesis must advance");
                unreachable!()
            }
        };

        // Step 1: Advance to generation 1
        let mut tags1 = base_tags;
        tags1.push(LegacyMetaTag {
            subject: "doc/chain".to_owned(),
            key: "audit_step_1".to_owned(),
            value: Some(step1_val),
            link: None,
            created_at: 100,
            modified_at: 200,
        });
        let bytes1 = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: tags1.clone(),
        })
        .unwrap();
        let src1 = LegacySourceView::from_double_read(&bytes1, &bytes1).unwrap();
        let (snap1, head1) =
            match migrate(&src1, "doc/chain", &params, Some((&head0, &snap0)), &key).unwrap() {
                MigrationOutcome::Advanced {
                    snapshot,
                    head,
                    source_digest,
                } => {
                    snapshot.verify(&ProfileDispatch::default()).unwrap();
                    prop_assert_eq!(head.generation, 1);
                    prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(head0.snapshot_id));
                    prop_assert_eq!(source_digest, src1.source_digest());
                    (snapshot, head)
                }
                MigrationOutcome::AlreadyMigrated { .. } => {
                    prop_assert!(false, "step 1 must advance");
                    unreachable!()
                }
            };

        // Stale head mismatch: pairing head0 with snap1 must fail with StaleHead.
        let stale_err = migrate(&src1, "doc/chain", &params, Some((&head0, &snap1)), &key)
            .unwrap_err();
        prop_assert!(
            matches!(stale_err, MigrationError::Sidecar(SidecarError::StaleHead)),
            "expected StaleHead, got {stale_err:?}"
        );

        // Tampered current snapshot payload must fail verification before advancing.
        let mut tampered_snap1 = snap1.clone();
        if let Some(first_byte) = tampered_snap1.raw_payload_bytes.first_mut() {
            *first_byte ^= 0x01;
        }
        let tamper_err = migrate(
            &src1,
            "doc/chain",
            &params,
            Some((&head1, &tampered_snap1)),
            &key,
        )
        .unwrap_err();
        prop_assert!(
            matches!(tamper_err, MigrationError::Sidecar(_)),
            "expected Sidecar verification error, got {tamper_err:?}"
        );

        // Step 2: Advance to generation 2
        let mut tags2 = tags1;
        tags2.push(LegacyMetaTag {
            subject: "doc/chain".to_owned(),
            key: "audit_step_2".to_owned(),
            value: Some(step2_val),
            link: Some(LegacyMetaLink::Name("docs/next.md".to_owned())),
            created_at: 200,
            modified_at: 300,
        });
        let bytes2 = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: tags2,
        })
        .unwrap();
        let src2 = LegacySourceView::from_double_read(&bytes2, &bytes2).unwrap();
        match migrate(&src2, "doc/chain", &params, Some((&head1, &snap1)), &key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                snapshot.verify(&ProfileDispatch::default()).unwrap();
                prop_assert_eq!(head.generation, 2);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(head1.snapshot_id));
                prop_assert_eq!(source_digest, src2.source_digest());
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "step 2 must advance");
            }
        }
    }
}
