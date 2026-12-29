//! Property-based audit tests for `id_store::collab_graph::witness`
//! (`NoteWitness::{create, revise, head, author, validate}` and
//! `DocumentLog::{has_note_witness, save_verified, attest, verified_snapshot, resume_checkpoint}`).

use ed25519_dalek::SigningKey;
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{Descriptor, DocumentLog, Session, snapshot_bytes};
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

fn make_template(
    origin_bytes: [u8; 32],
    owner_bytes: [u8; 32],
    build_bytes: [u8; 32],
    mode_idx: u8,
    class_idx: u8,
) -> Result<Descriptor, String> {
    let mode = match mode_idx % 4 {
        0 => "rich",
        1 => "markdown",
        2 => "plain",
        _ => "raw",
    };
    let classification = match class_idx % 3 {
        0 => "public",
        1 => "internal",
        _ => "private",
    };
    Descriptor::new(
        &hex64(origin_bytes),
        "namespace",
        &graph_id(owner_bytes),
        mode,
        &graph_id(build_bytes),
        classification,
    )
    .map_err(|err| format!("descriptor template failed: {err}"))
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
    fn prop_note_witness_create_save_verified_and_read_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        host_bytes in any::<[u8; 32]>(),
        mode_idx in any::<u8>(),
        class_idx in any::<u8>(),
        body in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("witness.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_template(origin_bytes, owner_bytes, build_bytes, mode_idx, class_idx)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm(&body);

        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create witness: {err}")))?;
        let author_vk = witness
            .author()
            .map_err(|err| TestCaseError::fail(format!("author: {err}")))?;
        prop_assert_eq!(author_vk, owner_vk);
        prop_assert_eq!(&desc.origin, &witness.head());
        prop_assert!(witness.validate(&desc, &pm, &[], None, owner_vk).is_ok());

        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let snap = log
            .save_verified(&desc, &[], None, &pm, &witness, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save_verified: {err}")))?;
        prop_assert_eq!(&snap.head, &witness.head());

        let has_w = log
            .has_note_witness(&doc_id, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness: {err}")))?;
        prop_assert!(has_w);

        let (read_snap, read_bytes) = log
            .verified_snapshot(&doc_id, None, owner_vk, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("verified_snapshot: {err}")))?;
        let expected_bytes = snapshot_bytes(&pm)
            .map_err(|err| TestCaseError::fail(format!("snapshot_bytes: {err}")))?;
        prop_assert_eq!(&read_snap, &snap);
        prop_assert_eq!(&read_bytes, &expected_bytes);

        let session = Session {
            doc: doc_id,
            session: "sess-resume".to_owned(),
            host: hex64(host_bytes),
            initial_head: snap.head.clone(),
            initial_version: 0,
        };
        let resumed = log
            .resume_checkpoint(&session, "sensitive", &snap, Some(owner_vk))
            .map_err(|err| TestCaseError::fail(format!("resume_checkpoint: {err}")))?;
        prop_assert!(resumed.is_none());
    }

    #[test]
    fn prop_note_witness_wrong_owner_or_mutated_pm_fails_closed(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body in "[a-zA-Z0-9]{1,32}",
    ) {
        prop_assume!(key_a != key_b);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("witness_reject.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer_a = SigningKey::from_bytes(&key_a);
        let signer_b = SigningKey::from_bytes(&key_b);
        let owner_a = *signer_a.verifying_key().as_bytes();
        let owner_b = *signer_b.verifying_key().as_bytes();
        prop_assume!(owner_a != owner_b);

        let template = make_template(origin_bytes, owner_bytes, build_bytes, 0, 0)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm(&body);
        let mutated_pm = sample_pm(&format!("{body}-tampered"));

        let (desc, witness) = NoteWitness::create(&signer_a, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create witness: {err}")))?;

        prop_assert!(witness.validate(&desc, &pm, &[], None, owner_b).is_err());
        prop_assert!(witness.validate(&desc, &mutated_pm, &[], None, owner_a).is_err());

        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        log.save_verified(&desc, &[], None, &pm, &witness, owner_a, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save_verified: {err}")))?;
        prop_assert!(log.verified_snapshot(&doc_id, None, owner_b, "sensitive").is_err());
    }

    #[test]
    fn prop_note_witness_revise_requires_parents_and_chains_causally(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body_v1 in "[a-z0-9]{1,24}",
        body_v2 in "[a-z0-9]{1,24}",
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("witness_revise.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 1, 1)
            .map_err(TestCaseError::fail)?;
        let pm1 = sample_pm(&body_v1);
        let pm2 = sample_pm(&body_v2);

        let (desc, w1) = NoteWitness::create(&signer, &template, &pm1, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        prop_assert!(NoteWitness::revise(&signer, &desc, Vec::new(), None, &pm2).is_err());

        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let s1 = log
            .save_verified(&desc, &[], None, &pm1, &w1, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save v1: {err}")))?;

        let parents = vec![s1.head.clone()];
        let w2 = NoteWitness::revise(&signer, &desc, parents.clone(), None, &pm2)
            .map_err(|err| TestCaseError::fail(format!("revise: {err}")))?;
        prop_assert_ne!(&w2.head(), &w1.head());
        prop_assert!(w2.validate(&desc, &pm2, &parents, None, owner_vk).is_ok());

        let s2 = log
            .save_verified(&desc, &parents, None, &pm2, &w2, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save v2: {err}")))?;
        let (pin_snap, _) = log
            .verified_snapshot(&doc_id, Some(&s2.head), owner_vk, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("verified_snapshot v2: {err}")))?;
        prop_assert_eq!(&pin_snap, &s2);
    }

    #[test]
    fn prop_unwitnessed_document_reports_false_until_attest(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body in "[a-z0-9]{1,24}",
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("witness_attest.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 2, 0)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm(&body);

        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;

        log.create(&desc, &pm)
            .map_err(|err| TestCaseError::fail(format!("unsigned create: {err}")))?;
        let before = log
            .has_note_witness(&doc_id, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness before: {err}")))?;
        prop_assert!(!before);
        prop_assert!(log.verified_snapshot(&doc_id, None, owner_vk, "sensitive").is_err());

        log.attest(&doc_id, &witness, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("attest: {err}")))?;
        let after = log
            .has_note_witness(&doc_id, "sensitive")
            .map_err(|err| TestCaseError::fail(format!("has_note_witness after: {err}")))?;
        prop_assert!(after);
        prop_assert!(log.verified_snapshot(&doc_id, None, owner_vk, "sensitive").is_ok());
    }

    #[test]
    fn prop_note_witness_serde_roundtrip_preserves_head_and_author(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        body in "[a-z0-9]{1,24}",
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 3, 2)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm(&body);

        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let encoded_json = serde_json::to_vec(&witness)
            .map_err(|err| TestCaseError::fail(format!("json encode: {err}")))?;
        let decoded_json: NoteWitness = serde_json::from_slice(&encoded_json)
            .map_err(|err| TestCaseError::fail(format!("json decode: {err}")))?;
        prop_assert_eq!(&decoded_json, &witness);
        prop_assert_eq!(decoded_json.head(), witness.head());
        prop_assert!(decoded_json.validate(&desc, &pm, &[], None, owner_vk).is_ok());

        let encoded_mp = rmp_serde::to_vec(&witness)
            .map_err(|err| TestCaseError::fail(format!("msgpack encode: {err}")))?;
        let decoded_mp: NoteWitness = rmp_serde::from_slice(&encoded_mp)
            .map_err(|err| TestCaseError::fail(format!("msgpack decode: {err}")))?;
        prop_assert_eq!(&decoded_mp, &witness);
        prop_assert_eq!(decoded_mp.author().ok(), Some(owner_vk));
    }
}
