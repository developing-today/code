//! Complementary property-based audit tests for
//! `id_store::collab_graph::witness` (Refs #32506).
//!
//! Covers invariants beyond basic round-trips:
//! - `NoteWitness::create` and `NoteWitness::validate` reject non-namespace
//!   owners, tampered descriptor fields (`mode`, `classification`, `owner.id`,
//!   `editor.build`), and mismatched creation/revision parent shapes.
//! - `DocumentLog::save_verified` atomically rolls back both snapshot and
//!   witness when the host `verify` callback fails.
//! - `DocumentLog::attest` is idempotent for the exact same witness, rolls
//!   back when `verify` fails, and rejects a wrong owner key.
//! - `DocumentLog::verified_snapshot` enforces classification ceilings and
//!   preserves both pinned historical and latest checkpoints across database
//!   reopen.
//! - `DocumentLog::resume_checkpoint` rejects mismatched owner keys, tampered
//!   cached snapshots, and lower classification ceilings.
//! - `NoteWitness` enforces `#[serde(deny_unknown_fields)]` on JSON decoding.

use anyhow::bail;
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{Descriptor, DocumentLog, Session, Through, snapshot_bytes};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn hex64(seed: [u8; 32]) -> String {
    hex::encode(seed)
}

fn graph_id(seed: [u8; 32]) -> String {
    format!("content/raw-blake3-256.{}", hex::encode(seed))
}

fn make_descriptor(
    origin_bytes: [u8; 32],
    owner_kind: &str,
    owner_bytes: [u8; 32],
    build_bytes: [u8; 32],
    mode: &str,
    classification: &str,
) -> Result<Descriptor, TestCaseError> {
    Descriptor::new(
        &hex64(origin_bytes),
        owner_kind,
        &graph_id(owner_bytes),
        mode,
        &graph_id(build_bytes),
        classification,
    )
    .map_err(|err| TestCaseError::fail(format!("descriptor failed: {err}")))
}

fn sample_pm(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": text }
                ]
            }
        ]
    })
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_non_namespace_owner_and_descriptor_tampering_rejected(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        other_owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        other_build_bytes in any::<[u8; 32]>(),
        body in "[a-z0-9]{1,24}",
    ) {
        prop_assume!(owner_bytes != other_owner_bytes);
        prop_assume!(build_bytes != other_build_bytes);

        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let pm = sample_pm(&body);

        // Non-namespace owner must be refused at creation time.
        let group_template = make_descriptor(
            origin_bytes,
            "group",
            owner_bytes,
            build_bytes,
            "rich",
            "private",
        )?;
        prop_assert!(NoteWitness::create(&signer, &group_template, &pm, nonce).is_err());

        // Valid namespace creation witness.
        let template = make_descriptor(
            origin_bytes,
            "namespace",
            owner_bytes,
            build_bytes,
            "rich",
            "private",
        )?;
        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;
        prop_assert!(witness.validate(&desc, &pm, &[], None, owner_vk).is_ok());

        // Mutating any descriptor field must invalidate the witness.
        let mut bad_mode = desc.clone();
        bad_mode.mode = "plain".to_owned();
        prop_assert!(witness.validate(&bad_mode, &pm, &[], None, owner_vk).is_err());

        let mut bad_class = desc.clone();
        bad_class.classification = "internal".to_owned();
        prop_assert!(witness.validate(&bad_class, &pm, &[], None, owner_vk).is_err());

        let mut bad_owner = desc.clone();
        bad_owner.owner.id = graph_id(other_owner_bytes);
        prop_assert!(witness.validate(&bad_owner, &pm, &[], None, owner_vk).is_err());

        let mut bad_build = desc.clone();
        bad_build.editor.build = graph_id(other_build_bytes);
        prop_assert!(witness.validate(&bad_build, &pm, &[], None, owner_vk).is_err());

        // Creation witness cannot validate with a non-empty parent list or a session frontier.
        let fake_parents = vec![witness.head()];
        prop_assert!(witness.validate(&desc, &pm, &fake_parents, None, owner_vk).is_err());
        let fake_through = Through {
            session: "sess-1".to_owned(),
            sequence: 0,
            operation: hex64(origin_bytes),
            version: 1,
        };
        prop_assert!(witness.validate(&desc, &pm, &[], Some(&fake_through), owner_vk).is_err());
    }

    #[test]
    fn prop_save_verified_verify_failure_rolls_back_atomically(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body1 in "[a-z0-9]{1,20}",
        body2 in "[a-z0-9]{1,20}",
    ) {
        prop_assume!(body1 != body2);

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("rollback.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_descriptor(
            origin_bytes,
            "namespace",
            owner_bytes,
            build_bytes,
            "markdown",
            "private",
        )?;
        let pm1 = sample_pm(&body1);
        let (desc, w1) = NoteWitness::create(&signer, &template, &pm1, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let doc_id = desc
            .id()
            .map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;

        // Failing verify callback on initial save must leave nothing persisted.
        let failed = log.save_verified(&desc, &[], None, &pm1, &w1, owner_vk, |_, _, _| {
            bail!("injected verify rejection")
        });
        prop_assert!(failed.is_err());
        prop_assert!(log.has_note_witness(&doc_id, "sensitive").is_err());
        prop_assert!(log.verified_snapshot(&doc_id, None, owner_vk, "sensitive").is_err());

        // Succeeding save persists origin.
        let s1 = log
            .save_verified(&desc, &[], None, &pm1, &w1, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save_verified 1: {err}")))?;

        // Failing verify callback on revision must not advance head.
        let pm2 = sample_pm(&body2);
        let parents = vec![s1.head.clone()];
        let w2 = NoteWitness::revise(&signer, &desc, parents.clone(), None, &pm2)
            .map_err(|err| TestCaseError::fail(format!("revise: {err}")))?;
        let failed_rev = log.save_verified(&desc, &parents, None, &pm2, &w2, owner_vk, |_, _, _| {
            bail!("injected revision verify rejection")
        });
        prop_assert!(failed_rev.is_err());

        let (current_snap, current_bytes) = log
            .verified_snapshot(&doc_id, None, owner_vk, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("verified_snapshot: {err}")))?;
        prop_assert_eq!(current_snap.head, s1.head);
        let expected_bytes = snapshot_bytes(&pm1)
            .map_err(|err| TestCaseError::fail(format!("snapshot_bytes: {err}")))?;
        prop_assert_eq!(current_bytes, expected_bytes);
    }

    #[test]
    fn prop_attest_rollback_idempotency_and_wrong_owner_rejection(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body in "[a-z0-9]{1,20}",
    ) {
        let signer_a = SigningKey::from_bytes(&key_a);
        let signer_b = SigningKey::from_bytes(&key_b);
        let owner_a = *signer_a.verifying_key().as_bytes();
        let owner_b = *signer_b.verifying_key().as_bytes();
        prop_assume!(owner_a != owner_b);

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("attest_invariants.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let template = make_descriptor(
            origin_bytes,
            "namespace",
            owner_bytes,
            build_bytes,
            "plain",
            "private",
        )?;
        let pm = sample_pm(&body);
        let (desc, witness) = NoteWitness::create(&signer_a, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let doc_id = desc
            .id()
            .map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;

        log.create(&desc, &pm)
            .map_err(|err| TestCaseError::fail(format!("unsigned create: {err}")))?;

        // Wrong owner must fail attest and keep has_note_witness == false.
        prop_assert!(log.attest(&doc_id, &witness, owner_b, |_, _, _| Ok(())).is_err());
        let after_wrong_owner = log
            .has_note_witness(&doc_id, "private")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness 1: {err}")))?;
        prop_assert!(!after_wrong_owner);

        // Failing verify callback must roll back attest.
        let failed = log.attest(&doc_id, &witness, owner_a, |_, _, _| {
            bail!("attest verify failed")
        });
        prop_assert!(failed.is_err());
        let after_failed_verify = log
            .has_note_witness(&doc_id, "private")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness 2: {err}")))?;
        prop_assert!(!after_failed_verify);

        // Valid attest succeeds and repeating the identical attest is idempotent.
        log.attest(&doc_id, &witness, owner_a, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("attest 1: {err}")))?;
        log.attest(&doc_id, &witness, owner_a, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("attest 2: {err}")))?;
        let after_ok = log
            .has_note_witness(&doc_id, "private")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness 3: {err}")))?;
        prop_assert!(after_ok);
    }

    #[test]
    fn prop_ceiling_enforcement_reopen_durability_and_resume_checkpoint_guards(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        body1 in "[a-z0-9]{1,20}",
        body2 in "[a-z0-9]{1,20}",
    ) {
        prop_assume!(body1 != body2);
        let signer_a = SigningKey::from_bytes(&key_a);
        let signer_b = SigningKey::from_bytes(&key_b);
        let owner_a = *signer_a.verifying_key().as_bytes();
        let owner_b = *signer_b.verifying_key().as_bytes();
        prop_assume!(owner_a != owner_b);

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let db_path = dir.path().join("reopen_ceiling.redb");

        let template = make_descriptor(
            origin_bytes,
            "namespace",
            owner_bytes,
            build_bytes,
            "rich",
            "private",
        )?;
        let pm1 = sample_pm(&body1);
        let pm2 = sample_pm(&body2);
        let (desc, w1) = NoteWitness::create(&signer_a, &template, &pm1, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let doc_id = desc
            .id()
            .map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;

        let (s1, s2) = {
            let log = DocumentLog::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("open 1: {err}")))?;
            let s1 = log
                .save_verified(&desc, &[], None, &pm1, &w1, owner_a, |_, _, _| Ok(()))
                .map_err(|err| TestCaseError::fail(format!("save 1: {err}")))?;
            let parents = vec![s1.head.clone()];
            let w2 = NoteWitness::revise(&signer_a, &desc, parents.clone(), None, &pm2)
                .map_err(|err| TestCaseError::fail(format!("revise: {err}")))?;
            let s2 = log
                .save_verified(&desc, &parents, None, &pm2, &w2, owner_a, |_, _, _| Ok(()))
                .map_err(|err| TestCaseError::fail(format!("save 2: {err}")))?;
            (s1, s2)
        };

        // Reopen database and verify pinned historical + latest checkpoints survive.
        let reopened = DocumentLog::open(&db_path)
            .map_err(|err| TestCaseError::fail(format!("open 2: {err}")))?;

        // Lower ceilings ("public", "internal") must be refused for a "private" document.
        prop_assert!(reopened.verified_snapshot(&doc_id, None, owner_a, "public").is_err());
        prop_assert!(reopened.verified_snapshot(&doc_id, None, owner_a, "internal").is_err());

        // Matching and higher ceilings succeed for both pinned origin and latest head.
        let (pin_snap, pin_bytes) = reopened
            .verified_snapshot(&doc_id, Some(&s1.head), owner_a, "private")
            .map_err(|err| TestCaseError::fail(format!("verified_snapshot pin: {err}")))?;
        prop_assert_eq!(&pin_snap, &s1);
        let expected_b1 = snapshot_bytes(&pm1)
            .map_err(|err| TestCaseError::fail(format!("snapshot_bytes 1: {err}")))?;
        prop_assert_eq!(pin_bytes, expected_b1);

        let (latest_snap, latest_bytes) = reopened
            .verified_snapshot(&doc_id, None, owner_a, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("verified_snapshot latest: {err}")))?;
        prop_assert_eq!(&latest_snap, &s2);
        let expected_b2 = snapshot_bytes(&pm2)
            .map_err(|err| TestCaseError::fail(format!("snapshot_bytes 2: {err}")))?;
        prop_assert_eq!(latest_bytes, expected_b2);

        // resume_checkpoint guards: wrong owner, tampered snapshot, and low ceiling must fail.
        let session = Session {
            doc: doc_id,
            session: "sess-reopen".to_owned(),
            host: hex64(host_bytes),
            initial_head: s2.head.clone(),
            initial_version: 0,
        };
        let ok_resume = reopened
            .resume_checkpoint(&session, "private", &s2, Some(owner_a))
            .map_err(|err| TestCaseError::fail(format!("resume_checkpoint ok: {err}")))?;
        prop_assert!(ok_resume.is_none());
        prop_assert!(reopened.resume_checkpoint(&session, "private", &s2, Some(owner_b)).is_err());
        prop_assert!(reopened.resume_checkpoint(&session, "public", &s2, Some(owner_a)).is_err());

        let mut tampered_cached = s2.clone();
        tampered_cached.bytes = tampered_cached.bytes.saturating_add(1);
        prop_assert!(
            reopened
                .resume_checkpoint(&session, "private", &tampered_cached, Some(owner_a))
                .is_err()
        );
    }

    #[test]
    fn prop_note_witness_json_denies_unknown_fields(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body in "[a-z0-9]{1,20}",
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let template = make_descriptor(
            origin_bytes,
            "namespace",
            owner_bytes,
            build_bytes,
            "raw",
            "public",
        )?;
        let pm = sample_pm(&body);
        let (_desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let mut val = serde_json::to_value(&witness)
            .map_err(|err| TestCaseError::fail(format!("to_value: {err}")))?;
        if let Some(map) = val.as_object_mut() {
            map.insert("unexpected_extra_field".to_owned(), json!(true));
        }
        let decoded: Result<NoteWitness, _> = serde_json::from_value(val);
        prop_assert!(decoded.is_err());
    }
}
