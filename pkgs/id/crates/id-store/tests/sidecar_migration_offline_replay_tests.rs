//! Defensive offline-replay, consistency-evidence, idempotence, and CAS
//! tamper-detection tests for `id_store::sidecar_migration`
//! (Refs #10270, Refs #9114, Refs #3447).

use anyhow::{Result, anyhow, ensure};
use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::encode_canonical;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use id_store::sidecar_snapshot::SidecarError;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "ns/offline-replay";
const TENANT: &str = "tenant/alpha";
const DOMAIN: &str = "id.sidecar/v1";
const SIGNER: &str = "offline-replay-migrator";

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn params_for(subject_name: &str, created_at: u64) -> Result<MigrationParams> {
    let subject_content_id = ContentId::of_bytes(PROFILE, subject_name.as_bytes())
        .map_err(|err| anyhow!("content id failed: {err:?}"))?;
    Ok(MigrationParams {
        subject_content_id,
        namespace_id: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        domain_context: DOMAIN.to_owned(),
        signer_id: SIGNER.to_owned(),
        payload_profile: PROFILE,
        created_at,
    })
}

fn encode_legacy_doc(doc: &LegacyMetaDoc) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(doc)?)
}

fn sample_tag(
    subject: &str,
    key: &str,
    value: Option<&str>,
    link: Option<LegacyMetaLink>,
    created_at: u64,
    modified_at: u64,
) -> LegacyMetaTag {
    LegacyMetaTag {
        subject: subject.to_owned(),
        key: key.to_owned(),
        value: value.map(str::to_owned),
        link,
        created_at,
        modified_at,
    }
}

#[test]
fn legacy_source_evidence_refuses_inconsistent_reads_and_digest_mismatch() -> Result<()> {
    let doc_a = LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag(
            "doc.md",
            "author",
            Some("alice"),
            None,
            100,
            100,
        )],
    };
    let doc_b = LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("doc.md", "author", Some("bob"), None, 100, 100)],
    };
    let bytes_a = encode_legacy_doc(&doc_a)?;
    let bytes_b = encode_legacy_doc(&doc_b)?;
    let digest_a = legacy_source_digest(&bytes_a);
    let digest_b = legacy_source_digest(&bytes_b);
    ensure!(digest_a != digest_b);

    // Byte-identical double read succeeds and records exact provenance digest.
    let view = LegacySourceView::from_double_read(&bytes_a, &bytes_a)?;
    ensure!(view.source_digest() == digest_a);
    ensure!(view.doc() == &doc_a);

    // Divergent double read fails closed with InconsistentReads carrying both digests.
    let err = match LegacySourceView::from_double_read(&bytes_a, &bytes_b) {
        Ok(_) => return Err(anyhow!("expected divergent double read to fail")),
        Err(err) => err,
    };
    ensure!(err.class() == "inconsistent_source");
    ensure!(
        err == MigrationError::InconsistentReads {
            first: digest_a,
            second: digest_b,
        }
    );

    // Attested read succeeds on matching digest and fails on mismatched digest.
    let attested = LegacySourceView::attested(&bytes_a, &digest_a)?;
    ensure!(attested == view);

    let mismatch = match LegacySourceView::attested(&bytes_a, &digest_b) {
        Ok(_) => return Err(anyhow!("expected digest mismatch to fail")),
        Err(err) => err,
    };
    ensure!(mismatch.class() == "digest_mismatch");
    ensure!(
        mismatch
            == MigrationError::DigestMismatch {
                expected: digest_b,
                actual: digest_a,
            }
    );

    Ok(())
}

#[test]
fn legacy_schema_pinning_refuses_unknown_fields_and_inverted_timestamps() -> Result<()> {
    // Unknown top-level field must fail closed (deny_unknown_fields).
    let unknown_top = br#"{"version":1,"tags":[],"extra":true}"#;
    let err_top = match parse_legacy(unknown_top) {
        Ok(_) => return Err(anyhow!("expected unknown top-level field to fail")),
        Err(err) => err,
    };
    ensure!(err_top.class() == "malformed_legacy");

    // Unknown tag field must fail closed.
    let unknown_tag = br#"{"version":1,"tags":[{"subject":"a","key":"k","created_at":1,"modified_at":1,"sneaky":1}]}"#;
    let err_tag = match LegacySourceView::from_double_read(unknown_tag, unknown_tag) {
        Ok(_) => return Err(anyhow!("expected unknown tag field to fail")),
        Err(err) => err,
    };
    ensure!(err_tag.class() == "malformed_legacy");

    // created_at > modified_at is rejected as InconsistentTag even when parse_legacy succeeds.
    let inverted = LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("doc.md", "edited", Some("v1"), None, 500, 499)],
    };
    let inverted_bytes = encode_legacy_doc(&inverted)?;
    ensure!(parse_legacy(&inverted_bytes)? == inverted);

    let err_inv = match LegacySourceView::from_double_read(&inverted_bytes, &inverted_bytes) {
        Ok(_) => return Err(anyhow!("expected inverted timestamps to fail")),
        Err(err) => err,
    };
    ensure!(err_inv.class() == "inconsistent_source");
    ensure!(matches!(
        err_inv,
        MigrationError::InconsistentTag {
            ref subject,
            ref key,
            ..
        } if subject == "doc.md" && key == "edited"
    ));

    // Equal timestamps (created_at == modified_at) are valid.
    let equal = LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("doc.md", "edited", Some("v1"), None, 500, 500)],
    };
    let equal_bytes = encode_legacy_doc(&equal)?;
    let _ = LegacySourceView::from_double_read(&equal_bytes, &equal_bytes)?;

    Ok(())
}

#[test]
fn subject_view_canonical_ordering_dedup_and_link_preservation() -> Result<()> {
    let tag_hash = sample_tag(
        "note.md",
        "rel",
        None,
        Some(LegacyMetaLink::Hash("deadbeef".to_owned())),
        10,
        20,
    );
    let tag_name = sample_tag(
        "note.md",
        "rel",
        Some("see also"),
        Some(LegacyMetaLink::Name("docs/guide.md".to_owned())),
        10,
        25,
    );

    let doc_ordered = LegacyMetaDoc {
        version: 1,
        tags: vec![tag_hash.clone(), tag_name.clone()],
    };
    let doc_reversed_with_dup = LegacyMetaDoc {
        version: 1,
        tags: vec![tag_name, tag_hash.clone(), tag_hash],
    };

    let bytes_a = encode_legacy_doc(&doc_ordered)?;
    let bytes_b = encode_legacy_doc(&doc_reversed_with_dup)?;
    let view_a = LegacySourceView::from_double_read(&bytes_a, &bytes_a)?.subject_view("note.md")?;
    let view_b = LegacySourceView::from_double_read(&bytes_b, &bytes_b)?.subject_view("note.md")?;

    ensure!(view_a == view_b);
    let rel_entries = view_a
        .get("rel")
        .ok_or_else(|| anyhow!("missing rel key in subject_view"))?;
    let rel_cbor = encode_canonical(rel_entries)?;
    ensure!(!rel_cbor.is_empty());

    // Absent subject returns SubjectAbsent.
    let err_absent =
        match LegacySourceView::from_double_read(&bytes_a, &bytes_a)?.subject_view("missing.md") {
            Ok(_) => return Err(anyhow!("expected absent subject to fail")),
            Err(err) => err,
        };
    ensure!(err_absent.class() == "subject_absent");
    ensure!(
        err_absent
            == MigrationError::SubjectAbsent {
                subject: "missing.md".to_owned(),
            }
    );

    Ok(())
}

#[test]
fn genesis_and_idempotent_replay_across_permuted_legacy_documents() -> Result<()> {
    let t1 = sample_tag("alpha.txt", "tag", Some("one"), None, 100, 100);
    let t2 = sample_tag("alpha.txt", "tag", Some("two"), None, 100, 105);

    let bytes_1 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![t1.clone(), t2.clone()],
    })?;
    let bytes_2 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![t2, t1.clone(), t1],
    })?;
    let digest_1 = legacy_source_digest(&bytes_1);
    let digest_2 = legacy_source_digest(&bytes_2);
    ensure!(digest_1 != digest_2);

    let source_1 = LegacySourceView::from_double_read(&bytes_1, &bytes_1)?;
    let source_2 = LegacySourceView::from_double_read(&bytes_2, &bytes_2)?;
    let params = params_for("alpha.txt", 1_700_000_000_000)?;
    let key = test_key(11);

    let (snap_0, head_0) = match migrate(&source_1, "alpha.txt", &params, None, &key)? {
        MigrationOutcome::Advanced {
            snapshot,
            head,
            source_digest,
        } => {
            ensure!(source_digest == digest_1);
            ensure!(head.generation == 0);
            ensure!(snapshot.body.generation == 0);
            ensure!(snapshot.body.parent_snapshot_id.is_none());
            snapshot.verify(&ProfileDispatch::default())?;
            (snapshot, head)
        }
        MigrationOutcome::AlreadyMigrated { .. } => {
            return Err(anyhow!("genesis migration must advance"));
        }
    };

    // Replaying with permuted/duplicated legacy JSON is idempotent and does not advance head.
    match migrate(
        &source_2,
        "alpha.txt",
        &params,
        Some((&head_0, &snap_0)),
        &key,
    )? {
        MigrationOutcome::AlreadyMigrated {
            head,
            snapshot_id,
            source_digest,
        } => {
            ensure!(head == head_0);
            ensure!(snapshot_id == head_0.snapshot_id);
            ensure!(source_digest == digest_2);
        }
        MigrationOutcome::Advanced { .. } => {
            return Err(anyhow!(
                "permuted identical view must report AlreadyMigrated"
            ));
        }
    }

    Ok(())
}

#[test]
fn cas_generation_advancement_and_previous_snapshot_chaining() -> Result<()> {
    let key = test_key(22);
    let params = params_for("chain.txt", 1_700_000_001_000)?;

    let v0_bytes = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("chain.txt", "rev", Some("0"), None, 10, 10)],
    })?;
    let v1_bytes = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("chain.txt", "rev", Some("1"), None, 10, 20)],
    })?;
    let v2_bytes = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("chain.txt", "rev", Some("2"), None, 10, 30)],
    })?;

    let s0 = LegacySourceView::from_double_read(&v0_bytes, &v0_bytes)?;
    let s1 = LegacySourceView::from_double_read(&v1_bytes, &v1_bytes)?;
    let s2 = LegacySourceView::from_double_read(&v2_bytes, &v2_bytes)?;

    let (snap0, head0) = match migrate(&s0, "chain.txt", &params, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => {
            return Err(anyhow!("expected genesis advance"));
        }
    };
    let (snap1, head1) = match migrate(&s1, "chain.txt", &params, Some((&head0, &snap0)), &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected gen 1 advance")),
    };
    ensure!(head1.generation == 1);
    ensure!(snap1.body.generation == 1);
    ensure!(snap1.body.parent_snapshot_id == Some(head0.snapshot_id));
    snap1.verify(&ProfileDispatch::default())?;

    let (snap2, head2) = match migrate(&s2, "chain.txt", &params, Some((&head1, &snap1)), &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected gen 2 advance")),
    };
    ensure!(head2.generation == 2);
    ensure!(snap2.body.generation == 2);
    ensure!(snap2.body.parent_snapshot_id == Some(head1.snapshot_id));
    snap2.verify(&ProfileDispatch::default())?;

    Ok(())
}

#[test]
fn stale_head_and_generation_mismatch_are_refused() -> Result<()> {
    let key = test_key(33);
    let params = params_for("stale.txt", 1_700_000_002_000)?;

    let b0 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("stale.txt", "k", Some("v0"), None, 1, 1)],
    })?;
    let b1 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("stale.txt", "k", Some("v1"), None, 1, 2)],
    })?;
    let b2 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("stale.txt", "k", Some("v2"), None, 1, 3)],
    })?;

    let s0 = LegacySourceView::from_double_read(&b0, &b0)?;
    let s1 = LegacySourceView::from_double_read(&b1, &b1)?;
    let s2 = LegacySourceView::from_double_read(&b2, &b2)?;

    let (snap0, head0) = match migrate(&s0, "stale.txt", &params, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected genesis")),
    };
    let (snap1, head1) = match migrate(&s1, "stale.txt", &params, Some((&head0, &snap0)), &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected gen 1")),
    };

    // Stale head paired with newer snapshot fails with StaleHead.
    let err_a = match migrate(&s2, "stale.txt", &params, Some((&head0, &snap1)), &key) {
        Ok(_) => return Err(anyhow!("expected stale head + newer snap to fail")),
        Err(err) => err,
    };
    ensure!(err_a == MigrationError::Sidecar(SidecarError::StaleHead));

    // Newer head paired with older snapshot fails with StaleHead.
    let err_b = match migrate(&s2, "stale.txt", &params, Some((&head1, &snap0)), &key) {
        Ok(_) => return Err(anyhow!("expected newer head + older snap to fail")),
        Err(err) => err,
    };
    ensure!(err_b == MigrationError::Sidecar(SidecarError::StaleHead));

    Ok(())
}

#[test]
fn tampered_current_snapshot_signature_or_payload_is_refused() -> Result<()> {
    let key = test_key(44);
    let params = params_for("tamper.txt", 1_700_000_003_000)?;

    let b0 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("tamper.txt", "k", Some("clean"), None, 10, 10)],
    })?;
    let s0 = LegacySourceView::from_double_read(&b0, &b0)?;

    let (snap0, head0) = match migrate(&s0, "tamper.txt", &params, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected genesis")),
    };

    // Tamper signature byte -> verify fails before AlreadyMigrated or Advanced.
    let mut bad_sig = snap0.clone();
    bad_sig.signature[0] ^= 0xFF;
    ensure!(migrate(&s0, "tamper.txt", &params, Some((&head0, &bad_sig)), &key).is_err());

    // Tamper payload byte -> verify fails before AlreadyMigrated or Advanced.
    let mut bad_payload = snap0;
    let first = bad_payload
        .raw_payload_bytes
        .first_mut()
        .ok_or_else(|| anyhow!("genesis payload must be non-empty"))?;
    *first ^= 0x01;
    ensure!(
        migrate(
            &s0,
            "tamper.txt",
            &params,
            Some((&head0, &bad_payload)),
            &key
        )
        .is_err()
    );

    Ok(())
}

#[test]
fn cross_scope_or_cross_subject_advancement_is_refused_by_cas() -> Result<()> {
    let key = test_key(55);
    let params_a = params_for("scope.txt", 1_700_000_004_000)?;

    let b0 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("scope.txt", "k", Some("v0"), None, 1, 1)],
    })?;
    let b1 = encode_legacy_doc(&LegacyMetaDoc {
        version: 1,
        tags: vec![sample_tag("scope.txt", "k", Some("v1"), None, 1, 2)],
    })?;
    let s0 = LegacySourceView::from_double_read(&b0, &b0)?;
    let s1 = LegacySourceView::from_double_read(&b1, &b1)?;

    let (snap0, head0) = match migrate(&s0, "scope.txt", &params_a, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected genesis")),
    };

    // Different tenant scope must be rejected on advance.
    let mut wrong_tenant = params_a.clone();
    wrong_tenant.tenant_scope = "tenant/beta".to_owned();
    ensure!(
        migrate(
            &s1,
            "scope.txt",
            &wrong_tenant,
            Some((&head0, &snap0)),
            &key
        )
        .is_err()
    );

    // Different namespace must be rejected on advance.
    let mut wrong_ns = params_a.clone();
    wrong_ns.namespace_id = "ns/other".to_owned();
    ensure!(migrate(&s1, "scope.txt", &wrong_ns, Some((&head0, &snap0)), &key).is_err());

    // Different subject_content_id must be rejected on advance.
    let wrong_subject = params_for("other-subject.txt", 1_700_000_004_000)?;
    ensure!(
        migrate(
            &s1,
            "scope.txt",
            &wrong_subject,
            Some((&head0, &snap0)),
            &key
        )
        .is_err()
    );

    Ok(())
}

#[test]
fn multi_subject_document_isolates_migrated_views_and_preserves_source_bytes() -> Result<()> {
    let doc = LegacyMetaDoc {
        version: 1,
        tags: vec![
            sample_tag("subj-a", "category", Some("notes"), None, 10, 10),
            sample_tag("subj-b", "category", Some("images"), None, 20, 25),
            sample_tag("subj-b", "pinned", None, None, 20, 25),
        ],
    };
    let bytes = encode_legacy_doc(&doc)?;
    let digest_before = legacy_source_digest(&bytes);
    let source = LegacySourceView::from_double_read(&bytes, &bytes)?;

    let key = test_key(66);
    let params_a = params_for("subj-a", 1_700_000_005_000)?;
    let params_b = params_for("subj-b", 1_700_000_005_000)?;

    let (snap_a, _head_a) = match migrate(&source, "subj-a", &params_a, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected genesis a")),
    };
    let (snap_b, _head_b) = match migrate(&source, "subj-b", &params_b, None, &key)? {
        MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
        MigrationOutcome::AlreadyMigrated { .. } => return Err(anyhow!("expected genesis b")),
    };

    let view_a = snap_a.view()?;
    let view_b = snap_b.view()?;
    ensure!(view_a.len() == 1 && view_a.contains_key("category"));
    ensure!(view_b.len() == 2 && view_b.contains_key("category") && view_b.contains_key("pinned"));
    ensure!(view_a != view_b);

    // Source bytes and digest remain completely unmodified after migrations.
    ensure!(legacy_source_digest(&bytes) == digest_before);
    ensure!(parse_legacy(&bytes)? == doc);

    Ok(())
}
