#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Complementary property-based audit suite for `id_store::sidecar_migration`
//! (run `055509`, Refs #4405, #20785).
//!
//! Covers:
//! - Exact BLAKE3 digest provenance and error classes on `from_double_read` mismatch
//!   (`InconsistentReads`) and `attested` mismatch (`DigestMismatch`).
//! - Multi-subject isolation in `LegacySourceView::subject_view` and `SubjectAbsent` rejection
//!   with stable error class `"subject_absent"`.
//! - Fail-closed `SidecarError::StaleHead` rejection when `migrate` receives a mismatched
//!   `(head, snapshot)` pair across generations, and idempotent `AlreadyMigrated` provenance.
//! - `legacy_source_digest` determinism and `parse_legacy` read immutability.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use id_store::sidecar_snapshot::SidecarError;
use proptest::prelude::*;

fn arb_link() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop_oneof![
        Just(None),
        "[0-9a-f]{8,24}".prop_map(|h| Some(LegacyMetaLink::Hash(h))),
        "[a-zA-Z0-9._/-]{1,20}".prop_map(|n| Some(LegacyMetaLink::Name(n))),
    ]
}

fn arb_tag(subject: &'static str) -> impl Strategy<Value = LegacyMetaTag> {
    (
        "[a-z][a-z0-9_-]{0,10}",
        prop::option::of("[a-zA-Z0-9 _.-]{0,20}"),
        arb_link(),
        0u64..1_000_000u64,
        0u64..500_000u64,
    )
        .prop_map(move |(key, value, link, created_at, delta)| LegacyMetaTag {
            subject: subject.to_owned(),
            key,
            value,
            link,
            created_at,
            modified_at: created_at.saturating_add(delta),
        })
}

fn make_params(created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, b"subject-055509")
            .unwrap(),
        namespace_id: "ns/audit-055509".to_owned(),
        tenant_scope: "tenant/audit-055509".to_owned(),
        domain_context: "sidecar.migration.audit".to_owned(),
        signer_id: "signer/audit-055509".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #[test]
    fn prop_double_read_and_attested_mismatch_report_exact_blake3_digests(
        first in prop::collection::vec(any::<u8>(), 0..96),
        second in prop::collection::vec(any::<u8>(), 0..96),
        flip_idx in 0usize..32usize,
    ) {
        let d1 = legacy_source_digest(&first);
        let d2 = legacy_source_digest(&second);
        prop_assert_eq!(d1, *blake3::hash(&first).as_bytes());
        prop_assert_eq!(d2, *blake3::hash(&second).as_bytes());

        if first != second {
            let err = LegacySourceView::from_double_read(&first, &second).unwrap_err();
            prop_assert_eq!(err.class(), "inconsistent_source");
            prop_assert_eq!(
                err,
                MigrationError::InconsistentReads {
                    first: d1,
                    second: d2,
                }
            );
        }

        let mut wrong_expected = d1;
        wrong_expected[flip_idx] ^= 0xFF;
        let att_err = LegacySourceView::attested(&first, &wrong_expected).unwrap_err();
        prop_assert_eq!(att_err.class(), "digest_mismatch");
        prop_assert_eq!(
            att_err,
            MigrationError::DigestMismatch {
                expected: wrong_expected,
                actual: d1,
            }
        );
    }

    #[test]
    fn prop_subject_isolation_and_absent_subject_rejection(
        alpha_tags in prop::collection::vec(arb_tag("alpha.md"), 1..6),
        beta_tags in prop::collection::vec(arb_tag("beta.md"), 0..6),
        version in 1u32..5u32,
    ) {
        let doc_alpha_only = LegacyMetaDoc {
            version,
            tags: alpha_tags.clone(),
        };
        let mut combined_tags = alpha_tags;
        combined_tags.extend(beta_tags);
        let doc_combined = LegacyMetaDoc {
            version,
            tags: combined_tags,
        };

        let bytes_alpha = serde_json::to_vec(&doc_alpha_only).unwrap();
        let bytes_combined = serde_json::to_vec(&doc_combined).unwrap();

        let view_alpha = LegacySourceView::from_double_read(&bytes_alpha, &bytes_alpha).unwrap();
        let view_combined =
            LegacySourceView::attested(&bytes_combined, &legacy_source_digest(&bytes_combined))
                .unwrap();

        // Tags belonging to beta.md must not affect alpha.md's converted view.
        prop_assert_eq!(
            view_alpha.subject_view("alpha.md").unwrap(),
            view_combined.subject_view("alpha.md").unwrap()
        );

        // Absent subject must fail closed with SubjectAbsent and stable class.
        let err = view_combined.subject_view("gamma.md").unwrap_err();
        prop_assert_eq!(err.class(), "subject_absent");
        prop_assert_eq!(
            err,
            MigrationError::SubjectAbsent {
                subject: "gamma.md".to_owned(),
            }
        );
    }

    #[test]
    fn prop_migrate_stale_head_fails_closed_and_already_migrated_preserves_provenance(
        tag1 in arb_tag("doc.md"),
        mut tag2 in arb_tag("doc.md"),
        key_seed in any::<[u8; 32]>(),
        created_at in 1u64..1_000_000u64,
    ) {
        // Ensure tag2 introduces a distinct key so generation 1 advances cleanly.
        tag2.key = format!("z_{}", tag2.key);

        let doc_v0 = LegacyMetaDoc {
            version: 1,
            tags: vec![tag1.clone()],
        };
        let doc_v1 = LegacyMetaDoc {
            version: 1,
            tags: vec![tag1, tag2],
        };

        let bytes_v0 = serde_json::to_vec(&doc_v0).unwrap();
        let bytes_v1 = serde_json::to_vec(&doc_v1).unwrap();
        let src_v0 = LegacySourceView::from_double_read(&bytes_v0, &bytes_v0).unwrap();
        let src_v1 = LegacySourceView::from_double_read(&bytes_v1, &bytes_v1).unwrap();

        let key = SigningKey::from_bytes(&key_seed);
        let params = make_params(created_at);

        // Genesis migration -> generation 0.
        let (snap_v0, head_v0) = match migrate(&src_v0, "doc.md", &params, None, &key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 0);
                prop_assert_eq!(source_digest, src_v0.source_digest());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                return Err(TestCaseError::fail("genesis must advance"));
            }
        };

        // Advance migration -> generation 1.
        let (snap_v1, head_v1) =
            match migrate(&src_v1, "doc.md", &params, Some((&head_v0, &snap_v0)), &key).unwrap() {
                MigrationOutcome::Advanced {
                    snapshot,
                    head,
                    source_digest,
                } => {
                    prop_assert_eq!(head.generation, 1);
                    prop_assert_eq!(source_digest, src_v1.source_digest());
                    (snapshot, head)
                }
                MigrationOutcome::AlreadyMigrated { .. } => {
                    return Err(TestCaseError::fail("distinct tag set must advance"));
                }
            };

        // Mismatched (head_v0, snap_v1) and (head_v1, snap_v0) must fail closed as StaleHead.
        let stale_a =
            migrate(&src_v1, "doc.md", &params, Some((&head_v0, &snap_v1)), &key).unwrap_err();
        prop_assert_eq!(stale_a, MigrationError::Sidecar(SidecarError::StaleHead));

        let stale_b =
            migrate(&src_v1, "doc.md", &params, Some((&head_v1, &snap_v0)), &key).unwrap_err();
        prop_assert_eq!(stale_b, MigrationError::Sidecar(SidecarError::StaleHead));

        // Re-migrating src_v1 against (head_v1, snap_v1) is idempotent and preserves provenance.
        let idem = migrate(&src_v1, "doc.md", &params, Some((&head_v1, &snap_v1)), &key).unwrap();
        prop_assert_eq!(
            idem,
            MigrationOutcome::AlreadyMigrated {
                head: head_v1.clone(),
                snapshot_id: head_v1.snapshot_id,
                source_digest: src_v1.source_digest(),
            }
        );
    }

    #[test]
    fn prop_parse_legacy_is_pure_and_agrees_with_source_view_doc(
        tags in prop::collection::vec(arb_tag("pure.md"), 0..8),
        version in 0u32..10u32,
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let parsed1 = parse_legacy(&bytes).unwrap();
        let parsed2 = parse_legacy(&bytes).unwrap();
        prop_assert_eq!(&parsed1, &doc);
        prop_assert_eq!(&parsed1, &parsed2);

        let digest = legacy_source_digest(&bytes);
        let from_double = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let from_att = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(from_double.doc(), &doc);
        prop_assert_eq!(from_att.doc(), &doc);
        prop_assert_eq!(from_double.source_digest(), digest);
        prop_assert_eq!(from_att.source_digest(), digest);
    }
}
