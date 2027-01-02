//! Property-based audit tests for `id_store::collab_graph::witness::divergence`.
//!
//! Covers:
//! 1. Per-batch authorization predicate enforcement (`authorized` callback must
//!    approve every batch on both fork branches).
//! 2. Exact un-re-encoded frame preservation, operation/version metadata,
//!    canonical ProseMirror snapshot decoding, and camelCase JSON serialization.
//! 3. Multi-checkpoint branch replay ordering (`base -> mid -> tip` vs `base -> right`)
//!    and ancestor/descendant rejection along the multi-checkpoint chain.
//! 4. Rejection of witness-only branches lacking signed step history (`through: None`).
//! 5. Rejection of unknown document IDs and unknown tip hashes.
//!
//! Refs #32509.

use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{Descriptor, DocumentLog, Session};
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

fn tagged_hex64(tag: u8, salt: u64) -> String {
    let mut bytes = [0_u8; 32];
    bytes[0] = tag;
    bytes[1..9].copy_from_slice(&salt.to_le_bytes());
    hex::encode(bytes)
}

fn tagged_graph_id(tag: u8, salt: u64) -> String {
    format!("content/raw-blake3-256.{}", tagged_hex64(tag, salt))
}

fn make_template(salt: u64, mode_idx: u8, classification: &str) -> Result<Descriptor, String> {
    let mode = match mode_idx % 4 {
        0 => "rich",
        1 => "markdown",
        2 => "plain",
        _ => "raw",
    };
    Descriptor::new(
        &tagged_hex64(1, salt),
        "namespace",
        &tagged_graph_id(2, salt),
        mode,
        &tagged_graph_id(3, salt),
        classification,
    )
    .map_err(|err| format!("template failed: {err}"))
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

struct SealedStep {
    head: String,
    operation: String,
    frame: Vec<u8>,
}

fn seal_step_with_authority(
    log: &DocumentLog,
    signer: &SigningKey,
    desc: &Descriptor,
    doc_id: &str,
    parent_head: &str,
    prev_txt: &str,
    next_txt: &str,
    session_name: &str,
    authority: &str,
) -> Result<SealedStep, String> {
    let owner_vk = *signer.verifying_key().as_bytes();
    let session = Session {
        doc: doc_id.to_owned(),
        session: session_name.to_owned(),
        host: hex::encode(owner_vk),
        initial_head: parent_head.to_owned(),
        initial_version: 0,
    };
    let step = json!({
        "stepType": "replace",
        "from": 1,
        "to": 1_usize.saturating_add(prev_txt.len()),
        "slice": { "content": [{ "type": "text", "text": next_txt }] }
    });
    let frame = rmp_serde::to_vec(&(1_u8, 0_u64, [step.clone()], 7_u8))
        .map_err(|err| format!("frame encode: {err}"))?;
    let signed = log
        .sign(&session, signer, authority, &frame)
        .map_err(|err| format!("sign {session_name}: {err}"))?;
    let expected = step;
    let auth_owned = authority.to_owned();
    let batch = log
        .accept(
            &session,
            &signed,
            move |b| b.authority == auth_owned,
            move |steps| {
                if steps == [expected] {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("step mismatch"))
                }
            },
        )
        .map_err(|err| format!("accept {session_name}: {err}"))?;
    let frontier = batch.through();
    let operation = frontier.operation.clone();
    let pm = sample_pm(next_txt);
    let witness = NoteWitness::revise(
        signer,
        desc,
        vec![parent_head.to_owned()],
        Some(frontier.clone()),
        &pm,
    )
    .map_err(|err| format!("revise {session_name}: {err}"))?;
    let saved = log
        .save_verified(
            desc,
            &[parent_head.to_owned()],
            Some(frontier),
            &pm,
            &witness,
            owner_vk,
            |_, _, _| Ok(()),
        )
        .map_err(|err| format!("save {session_name}: {err}"))?;
    Ok(SealedStep {
        head: saved.head,
        operation,
        frame,
    })
}

fn create_base_doc(
    log: &DocumentLog,
    signer: &SigningKey,
    nonce: [u8; 32],
    salt: u64,
    mode_idx: u8,
    classification: &str,
    base_txt: &str,
) -> Result<(Descriptor, String, String), String> {
    let owner_vk = *signer.verifying_key().as_bytes();
    let template = make_template(salt, mode_idx, classification)?;
    let base_pm = sample_pm(base_txt);
    let (desc, w_base) = NoteWitness::create(signer, &template, &base_pm, nonce)
        .map_err(|err| format!("create: {err}"))?;
    let doc_id = desc.id().map_err(|err| format!("doc id: {err}"))?;
    let s_base = log
        .save_verified(&desc, &[], None, &base_pm, &w_base, owner_vk, |_, _, _| {
            Ok(())
        })
        .map_err(|err| format!("save base: {err}"))?;
    Ok((desc, doc_id, s_base.head))
}

proptest! {
    #![proptest_config(proptest_cfg(16))]

    /// `verified_divergence` enforces the host's `authorized` predicate on every
    /// batch across both branches: denying either branch's authority fails closed.
    #[test]
    fn prop_verified_divergence_rejects_unauthorized_batch_predicate(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
        base_txt in "[a-z0-9]{1,12}",
        left_txt in "[a-z0-9]{1,12}",
        right_txt in "[a-z0-9]{1,12}",
    ) {
        prop_assume!(left_txt != right_txt);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_pred.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head) =
            create_base_doc(&log, &signer, nonce, salt, 0, "public", &base_txt)
                .map_err(TestCaseError::fail)?;
        let auth_left = tagged_graph_id(10, salt);
        let auth_right = tagged_graph_id(11, salt);

        let left = seal_step_with_authority(
            &log,
            &signer,
            &desc,
            &doc_id,
            &base_head,
            &base_txt,
            &left_txt,
            "pred-left",
            &auth_left,
        )
        .map_err(TestCaseError::fail)?;
        let right = seal_step_with_authority(
            &log,
            &signer,
            &desc,
            &doc_id,
            &base_head,
            &base_txt,
            &right_txt,
            "pred-right",
            &auth_right,
        )
        .map_err(TestCaseError::fail)?;

        // Allowing both authorities succeeds.
        let both_ok = log.verified_divergence(
            &doc_id,
            [left.head.as_str(), right.head.as_str()],
            owner_vk,
            "sensitive",
            &desc.editor.build,
            |b| b.authority == auth_left || b.authority == auth_right,
        );
        prop_assert!(both_ok.is_ok());

        // Denying left, denying right, or denying all must fail closed.
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left.head.as_str(), right.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |b| b.authority == auth_right,
            )
            .is_err()
        );
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left.head.as_str(), right.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |b| b.authority == auth_left,
            )
            .is_err()
        );
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left.head.as_str(), right.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| false,
            )
            .is_err()
        );
    }

    /// `verified_divergence` preserves exact un-re-encoded frame bytes,
    /// operation hashes, base versions, canonical ProseMirror payloads, and
    /// camelCase JSON serialization (`baseVersion`).
    #[test]
    fn prop_verified_divergence_preserves_exact_frames_and_batch_metadata(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
        mode_idx in any::<u8>(),
        base_txt in "[a-z0-9]{1,12}",
        left_txt in "[a-z0-9]{1,12}",
        right_txt in "[a-z0-9]{1,12}",
    ) {
        prop_assume!(left_txt != right_txt);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_frames.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head) =
            create_base_doc(&log, &signer, nonce, salt, mode_idx, "public", &base_txt)
                .map_err(TestCaseError::fail)?;
        let auth = tagged_graph_id(12, salt);

        let left = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, &base_txt, &left_txt, "frame-left", &auth,
        )
        .map_err(TestCaseError::fail)?;
        let right = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, &base_txt, &right_txt, "frame-right", &auth,
        )
        .map_err(TestCaseError::fail)?;

        let div = log
            .verified_divergence(
                &doc_id,
                [left.head.as_str(), right.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("verified_divergence: {err}")))?;

        prop_assert_eq!(&div.base.pm, &sample_pm(&base_txt));
        prop_assert_eq!(&div.left.tip.pm, &sample_pm(&left_txt));
        prop_assert_eq!(&div.right.tip.pm, &sample_pm(&right_txt));

        prop_assert_eq!(div.left.batches.len(), 1);
        prop_assert_eq!(div.right.batches.len(), 1);
        prop_assert_eq!(&div.left.batches[0].operation, &left.operation);
        prop_assert_eq!(&div.right.batches[0].operation, &right.operation);
        prop_assert_eq!(div.left.batches[0].base_version, 0);
        prop_assert_eq!(div.right.batches[0].base_version, 0);
        prop_assert_eq!(&div.left.batches[0].frame, &left.frame);
        prop_assert_eq!(&div.right.batches[0].frame, &right.frame);

        let encoded = serde_json::to_value(&div)
            .map_err(|err| TestCaseError::fail(format!("serialize divergence: {err}")))?;
        prop_assert_eq!(encoded.get("doc").and_then(Value::as_str), Some(doc_id.as_str()));
        prop_assert!(
            encoded
                .pointer("/left/batches/0/baseVersion")
                .and_then(Value::as_u64)
                == Some(0)
        );
    }

    /// A multi-checkpoint branch (`base -> mid -> left_tip`) emits its signed
    /// batches in forward replay order `[mid, left_tip]` with unique base `base`,
    /// and rejects `[mid, left_tip]` as comparable ancestor/descendant pins.
    #[test]
    fn prop_verified_divergence_multi_checkpoint_branch_orders_batches_in_replay_order(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
        base_txt in "[a-z0-9]{1,10}",
        mid_txt in "[a-z0-9]{1,10}",
        left_txt in "[a-z0-9]{1,10}",
        right_txt in "[a-z0-9]{1,10}",
    ) {
        prop_assume!(mid_txt != right_txt && left_txt != right_txt && mid_txt != left_txt);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_multi.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head) =
            create_base_doc(&log, &signer, nonce, salt, 1, "public", &base_txt)
                .map_err(TestCaseError::fail)?;
        let auth = tagged_graph_id(14, salt);

        let mid = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, &base_txt, &mid_txt, "multi-mid", &auth,
        )
        .map_err(TestCaseError::fail)?;
        let left_tip = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &mid.head, &mid_txt, &left_txt, "multi-tip", &auth,
        )
        .map_err(TestCaseError::fail)?;
        let right_tip = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, &base_txt, &right_txt, "multi-right", &auth,
        )
        .map_err(TestCaseError::fail)?;

        let div = log
            .verified_divergence(
                &doc_id,
                [left_tip.head.as_str(), right_tip.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("verified_divergence: {err}")))?;

        prop_assert_eq!(&div.base.head, &base_head);
        prop_assert_eq!(div.left.batches.len(), 2);
        prop_assert_eq!(&div.left.batches[0].operation, &mid.operation);
        prop_assert_eq!(&div.left.batches[1].operation, &left_tip.operation);
        prop_assert_eq!(&div.left.batches[0].frame, &mid.frame);
        prop_assert_eq!(&div.left.batches[1].frame, &left_tip.frame);
        prop_assert_eq!(div.right.batches.len(), 1);
        prop_assert_eq!(&div.right.batches[0].operation, &right_tip.operation);

        // Comparable ancestor/descendant pair on the left chain must fail closed.
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [mid.head.as_str(), left_tip.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
    }

    /// A witness-only revision (`through: None`) on a fork branch must fail
    /// closed with missing signed step history.
    #[test]
    fn prop_verified_divergence_rejects_witness_only_branch_without_signed_step_history(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
        base_txt in "[a-z0-9]{1,10}",
        left_txt in "[a-z0-9]{1,10}",
        right_txt in "[a-z0-9]{1,10}",
    ) {
        prop_assume!(left_txt != right_txt);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_nostep.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head) =
            create_base_doc(&log, &signer, nonce, salt, 2, "public", &base_txt)
                .map_err(TestCaseError::fail)?;
        let auth = tagged_graph_id(15, salt);

        let left = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, &base_txt, &left_txt, "signed-left", &auth,
        )
        .map_err(TestCaseError::fail)?;

        // Right branch is witness-only (`through: None`).
        let right_pm = sample_pm(&right_txt);
        let w_right = NoteWitness::revise(
            &signer,
            &desc,
            vec![base_head.clone()],
            None,
            &right_pm,
        )
        .map_err(|err| TestCaseError::fail(format!("revise right: {err}")))?;
        let s_right = log
            .save_verified(
                &desc,
                &[base_head],
                None,
                &right_pm,
                &w_right,
                owner_vk,
                |_, _, _| Ok(()),
            )
            .map_err(|err| TestCaseError::fail(format!("save right: {err}")))?;

        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left.head.as_str(), s_right.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
    }

    /// Unknown document IDs and unknown tip hashes both fail closed.
    #[test]
    fn prop_verified_divergence_rejects_unknown_doc_or_unknown_tip(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_unknown.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head) =
            create_base_doc(&log, &signer, nonce, salt, 3, "public", "base")
                .map_err(TestCaseError::fail)?;
        let auth = tagged_graph_id(16, salt);
        let left = seal_step_with_authority(
            &log, &signer, &desc, &doc_id, &base_head, "base", "left", "unk-left", &auth,
        )
        .map_err(TestCaseError::fail)?;

        let bogus_doc = tagged_graph_id(90, salt);
        let bogus_head = tagged_hex64(91, salt);

        prop_assert!(
            log.verified_divergence(
                &bogus_doc,
                [left.head.as_str(), bogus_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left.head.as_str(), bogus_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [bogus_head.as_str(), left.head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
    }
}
