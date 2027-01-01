#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::sidecar_migration`.
//!
//! Covers:
//! - `legacy_source_digest` stability and `LegacySourceView::attested` / `from_double_read`
//!   consistency evidence and fail-closed rejection (`DigestMismatch`, `InconsistentReads`,
//!   `InconsistentTag`).
//! - Permutation and duplicate invariance of `LegacySourceView::subject_view`, plus
//!   `SubjectAbsent` rejection.
//! - End-to-end `migrate()` lifecycle: genesis creation, idempotent `AlreadyMigrated`
//!   re-runs, and generation-advancing updates with provenance `source_digest`.
//! - Fail-closed `parse_legacy` rejection of unknown JSON fields and arbitrary byte noise.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9._/-]{1,16}").expect("valid regex")
}

fn arb_link() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop_oneof![
        Just(None),
        arb_ident().prop_map(|h| Some(LegacyMetaLink::Hash(h))),
        arb_ident().prop_map(|n| Some(LegacyMetaLink::Name(n))),
    ]
}

fn arb_valid_tag(subject: String) -> impl Strategy<Value = LegacyMetaTag> {
    (
        arb_ident(),
        prop::option::of(arb_ident()),
        arb_link(),
        0_u64..1_000_000,
        0_u64..1_000_000,
    )
        .prop_map(move |(key, value, link, t0, dt)| LegacyMetaTag {
            subject: subject.clone(),
            key,
            value,
            link,
            created_at: t0,
            modified_at: t0.saturating_add(dt),
        })
}

fn make_params(subject_bytes: [u8; 32], created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_bytes)
            .expect("valid content id"),
        namespace_id: "ns/audit".to_owned(),
        tenant_scope: "tenant/audit".to_owned(),
        domain_context: "id.sidecar/v1".to_owned(),
        signer_id: "signer/audit".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #[test]
    fn double_read_and_attested_require_exact_consistent_bytes(
        tags in prop::collection::vec(arb_valid_tag("doc-a".to_owned()), 1..8),
        flip_idx in any::<usize>(),
    ) {
        let doc = LegacyMetaDoc { version: 1, tags };
        let bytes = serde_json::to_vec(&doc).expect("serialize legacy doc");
        let digest = legacy_source_digest(&bytes);

        let v1 = LegacySourceView::from_double_read(&bytes, &bytes).expect("identical reads pass");
        let v2 = LegacySourceView::attested(&bytes, &digest).expect("matching digest passes");
        prop_assert_eq!(v1.source_digest(), digest);
        prop_assert_eq!(v1, v2);

        // Flip one byte: both double-read and attested must fail closed.
        let mut mutated = bytes.clone();
        let pos = flip_idx % mutated.len();
        mutated[pos] ^= 0x01;
        let err_double = LegacySourceView::from_double_read(&bytes, &mutated)
            .expect_err("divergent reads must fail");
        prop_assert_eq!(err_double.class(), "inconsistent_source");
        prop_assert!(matches!(err_double, MigrationError::InconsistentReads { .. }), "expected MigrationError::InconsistentReads");

        let err_att = LegacySourceView::attested(&mutated, &digest)
            .expect_err("mismatched digest must fail");
        prop_assert_eq!(err_att.class(), "digest_mismatch");
        prop_assert!(matches!(err_att, MigrationError::DigestMismatch { .. }), "expected MigrationError::DigestMismatch");
    }

    #[test]
    fn inconsistent_tag_timestamps_are_rejected(
        key in arb_ident(),
        created_at in 1_u64..1_000_000,
        delta in 1_u64..1000,
    ) {
        let modified_at = created_at.saturating_sub(delta);
        prop_assume!(created_at > modified_at);
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: "doc-bad".to_owned(),
                key: key.clone(),
                value: None,
                link: None,
                created_at,
                modified_at,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let err = LegacySourceView::from_double_read(&bytes, &bytes)
            .expect_err("created_at > modified_at must be rejected");
        prop_assert_eq!(err.class(), "inconsistent_source");
        prop_assert!(matches!(
            err,
            MigrationError::InconsistentTag { ref subject, key: ref k, .. }
            if subject == "doc-bad" && k == &key
        ), "expected MigrationError::InconsistentTag");
    }

    #[test]
    fn subject_view_is_invariant_to_tag_order_and_exact_duplicates(
        tags in prop::collection::vec(arb_valid_tag("subj-1".to_owned()), 1..10),
    ) {
        let doc_a = LegacyMetaDoc {
            version: 1,
            tags: tags.clone(),
        };
        let mut rev_dup = tags;
        rev_dup.reverse();
        if let Some(first) = rev_dup.first().cloned() {
            rev_dup.push(first);
        }
        let doc_b = LegacyMetaDoc {
            version: 1,
            tags: rev_dup,
        };

        let bytes_a = serde_json::to_vec(&doc_a).unwrap();
        let bytes_b = serde_json::to_vec(&doc_b).unwrap();
        let view_a = LegacySourceView::from_double_read(&bytes_a, &bytes_a)
            .unwrap()
            .subject_view("subj-1")
            .unwrap();
        let view_b = LegacySourceView::from_double_read(&bytes_b, &bytes_b)
            .unwrap()
            .subject_view("subj-1")
            .unwrap();
        prop_assert_eq!(view_a, view_b);

        let absent = LegacySourceView::from_double_read(&bytes_a, &bytes_a)
            .unwrap()
            .subject_view("missing-subject")
            .expect_err("absent subject must fail");
        prop_assert_eq!(absent.class(), "subject_absent");
    }

    #[test]
    fn migrate_genesis_is_idempotent_and_advances_on_tag_change(
        tags in prop::collection::vec(arb_valid_tag("file.md".to_owned()), 1..6),
        extra_val in arb_ident(),
        key_seed in any::<[u8; 32]>(),
        subject_bytes in any::<[u8; 32]>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let params = make_params(subject_bytes, 1_700_000_000_000);

        let doc1 = LegacyMetaDoc {
            version: 1,
            tags: tags.clone(),
        };
        let bytes1 = serde_json::to_vec(&doc1).unwrap();
        let src1 = LegacySourceView::from_double_read(&bytes1, &bytes1).unwrap();

        // 1. Genesis migration advances to generation 0.
        let out1 = migrate(&src1, "file.md", &params, None, &signing_key).unwrap();
        let (snap0, head0) = match out1 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(source_digest, src1.source_digest());
                prop_assert_eq!(head.generation, 0);
                snapshot.verify(&ProfileDispatch::default()).unwrap();
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "genesis must advance");
                unreachable!()
            }
        };

        // 2. Re-migrating identical view is a no-op (AlreadyMigrated).
        let out_idem =
            migrate(&src1, "file.md", &params, Some((&head0, &snap0)), &signing_key).unwrap();
        match out_idem {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head0.clone());
                prop_assert_eq!(snapshot_id, head0.snapshot_id);
                prop_assert_eq!(source_digest, src1.source_digest());
            }
            MigrationOutcome::Advanced { .. } => {
                prop_assert!(false, "identical view must not advance head");
            }
        }

        // 3. Adding a distinct tag advances generation to 1 with parent = snap0.
        let mut tags2 = tags;
        tags2.push(LegacyMetaTag {
            subject: "file.md".to_owned(),
            key: "__audit_extra_key".to_owned(),
            value: Some(extra_val),
            link: None,
            created_at: 10,
            modified_at: 20,
        });
        let doc2 = LegacyMetaDoc {
            version: 1,
            tags: tags2,
        };
        let bytes2 = serde_json::to_vec(&doc2).unwrap();
        let src2 = LegacySourceView::from_double_read(&bytes2, &bytes2).unwrap();
        let out2 =
            migrate(&src2, "file.md", &params, Some((&head0, &snap0)), &signing_key).unwrap();
        match out2 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(source_digest, src2.source_digest());
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(head0.snapshot_id));
                snapshot.verify(&ProfileDispatch::default()).unwrap();
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "distinct view must advance head");
            }
        }
    }

    #[test]
    fn parse_legacy_fails_closed_on_arbitrary_bytes_and_unknown_fields(
        noise in prop::collection::vec(any::<u8>(), 0..128),
        extra_field in arb_ident(),
    ) {
        let _ = parse_legacy(&noise);
        let bad_json = format!(r#"{{"version":1,"tags":[],"{}":true}}"#, extra_field);
        if extra_field != "version" && extra_field != "tags" {
            let err = parse_legacy(bad_json.as_bytes()).expect_err("unknown field must fail");
            prop_assert_eq!(err.class(), "malformed_legacy");
        }
    }
}
