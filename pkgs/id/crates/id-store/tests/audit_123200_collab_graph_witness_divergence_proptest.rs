//! Property-based audit tests for `id_store::collab_graph::witness::divergence`
//! (`DocumentLog::verified_divergence`, common-base discovery, incomparable pin checks,
//! owner/build/ceiling enforcement, and parent-order symmetry).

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

/// Seal one fork branch the way production's own fixture does
/// (tests/collab_divergence.rs `insert`/`seal`): sign and accept a real
/// session batch carrying the whole-text replace step, then revise the
/// witness with `Some(batch.through())`. A witness-only revision has
/// `through: None`, and `verified_divergence`'s branch walk refuses an
/// empty span as "missing signed step history"
/// (src/collab_graph/witness/divergence.rs:216).
fn seal_branch(
    log: &DocumentLog,
    signer: &SigningKey,
    desc: &Descriptor,
    doc_id: &str,
    base_head: &str,
    base_txt: &str,
    branch_txt: &str,
    session_name: &str,
    salt: u64,
) -> Result<String, String> {
    let owner_vk = *signer.verifying_key().as_bytes();
    let session = Session {
        doc: doc_id.to_owned(),
        session: session_name.to_owned(),
        host: hex::encode(owner_vk),
        initial_head: base_head.to_owned(),
        initial_version: 0,
    };
    let authority = tagged_graph_id(4, salt);
    let step = json!({
        "stepType": "replace",
        "from": 1,
        "to": 1 + base_txt.len(),
        "slice": { "content": [{ "type": "text", "text": branch_txt }] }
    });
    let frame = rmp_serde::to_vec(&(1_u8, 0_u64, [step.clone()], 7_u8))
        .map_err(|err| format!("frame: {err}"))?;
    let signed = log
        .sign(&session, signer, &authority, &frame)
        .map_err(|err| format!("sign {session_name}: {err}"))?;
    let expected = step.clone();
    let batch = log
        .accept(
            &session,
            &signed,
            |b| b.authority == authority,
            move |steps| {
                if steps == [expected] {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("step mismatch"))
                }
            },
        )
        .map_err(|err| format!("accept {session_name}: {err}"))?;
    let pm = sample_pm(branch_txt);
    let witness = NoteWitness::revise(
        signer,
        desc,
        vec![base_head.to_owned()],
        Some(batch.through()),
        &pm,
    )
    .map_err(|err| format!("revise {session_name}: {err}"))?;
    let saved = log
        .save_verified(
            desc,
            &[base_head.to_owned()],
            Some(batch.through()),
            &pm,
            &witness,
            owner_vk,
            |_, _, _| Ok(()),
        )
        .map_err(|err| format!("save {session_name}: {err}"))?;
    Ok(saved.head)
}

fn create_fork(
    log: &DocumentLog,
    signer: &SigningKey,
    nonce: [u8; 32],
    salt: u64,
    mode_idx: u8,
    classification: &str,
    base_txt: &str,
    left_txt: &str,
    right_txt: &str,
) -> Result<(Descriptor, String, String, String, String), String> {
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

    let left_head = seal_branch(
        log,
        signer,
        &desc,
        &doc_id,
        &s_base.head,
        base_txt,
        left_txt,
        "audit-left",
        salt,
    )?;
    let right_head = seal_branch(
        log,
        signer,
        &desc,
        &doc_id,
        &s_base.head,
        base_txt,
        right_txt,
        "audit-right",
        salt,
    )?;

    Ok((desc, doc_id, s_base.head, left_head, right_head))
}

proptest! {
    #![proptest_config(proptest_cfg(20))]

    #[test]
    fn prop_verified_divergence_real_fork_finds_common_base_and_tips(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
        mode_idx in any::<u8>(),
        base_txt in "[a-z0-9]{1,16}",
        left_txt in "[a-z0-9]{1,16}",
        right_txt in "[a-z0-9]{1,16}",
    ) {
        prop_assume!(left_txt != right_txt);
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_ok.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head, left_head, right_head) = create_fork(
            &log,
            &signer,
            nonce,
            salt,
            mode_idx,
            "public",
            &base_txt,
            &left_txt,
            &right_txt,
        )
        .map_err(TestCaseError::fail)?;

        let div = log
            .verified_divergence(
                &doc_id,
                [left_head.as_str(), right_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("verified_divergence: {err}")))?;

        prop_assert_eq!(&div.doc, &doc_id);
        prop_assert_eq!(&div.mode, &desc.mode);
        prop_assert_eq!(&div.base.head, &base_head);
        prop_assert_eq!(&div.left.tip.head, &left_head);
        prop_assert_eq!(&div.right.tip.head, &right_head);
    }

    #[test]
    fn prop_verified_divergence_rejects_same_pin_or_ancestor_descendant(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_same.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();

        let (desc, doc_id, base_head, left_head, _right_head) = create_fork(
            &log, &signer, nonce, salt, 0, "public", "base", "left-a", "right-b",
        )
        .map_err(TestCaseError::fail)?;

        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left_head.as_str(), left_head.as_str()],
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
                [base_head.as_str(), left_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
    }

    #[test]
    fn prop_verified_divergence_rejects_wrong_owner_or_wrong_build(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        prop_assume!(key_a != key_b);
        let signer_a = SigningKey::from_bytes(&key_a);
        let signer_b = SigningKey::from_bytes(&key_b);
        let owner_a = *signer_a.verifying_key().as_bytes();
        let owner_b = *signer_b.verifying_key().as_bytes();
        prop_assume!(owner_a != owner_b);

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_auth.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let (desc, doc_id, _base_head, left_head, right_head) = create_fork(
            &log, &signer_a, nonce, salt, 1, "public", "base", "left-1", "right-2",
        )
        .map_err(TestCaseError::fail)?;

        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left_head.as_str(), right_head.as_str()],
                owner_b,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left_head.as_str(), right_head.as_str()],
                owner_a,
                "sensitive",
                &tagged_graph_id(99, salt),
                |_| true,
            )
            .is_err()
        );
    }

    #[test]
    fn prop_verified_divergence_rejects_ceiling_below_classification(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_ceil.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let (desc, doc_id, _base_head, left_head, right_head) = create_fork(
            &log, &signer, nonce, salt, 2, "private", "base", "left-p", "right-p",
        )
        .map_err(TestCaseError::fail)?;

        prop_assert!(
            log.verified_divergence(
                &doc_id,
                [left_head.as_str(), right_head.as_str()],
                owner_vk,
                "internal",
                &desc.editor.build,
                |_| true,
            )
            .is_err()
        );
    }

    #[test]
    fn prop_verified_divergence_swapped_parents_swaps_tips(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("div_swap.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let (desc, doc_id, base_head, left_head, right_head) = create_fork(
            &log, &signer, nonce, salt, 3, "public", "b0", "branch-left", "branch-right",
        )
        .map_err(TestCaseError::fail)?;

        let div_lr = log
            .verified_divergence(
                &doc_id,
                [left_head.as_str(), right_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("lr: {err}")))?;
        let div_rl = log
            .verified_divergence(
                &doc_id,
                [right_head.as_str(), left_head.as_str()],
                owner_vk,
                "sensitive",
                &desc.editor.build,
                |_| true,
            )
            .map_err(|err| TestCaseError::fail(format!("rl: {err}")))?;

        prop_assert_eq!(&div_lr.base.head, &base_head);
        prop_assert_eq!(&div_rl.base.head, &base_head);
        prop_assert_eq!(&div_lr.left.tip.head, &div_rl.right.tip.head);
        prop_assert_eq!(&div_lr.right.tip.head, &div_rl.left.tip.head);
    }
}
