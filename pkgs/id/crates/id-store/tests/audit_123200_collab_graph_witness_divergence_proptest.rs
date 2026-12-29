//! Property-based audit tests for `id_store::collab_graph::witness::divergence`
//! (`DocumentLog::verified_divergence`, common-base discovery, incomparable pin checks,
//! owner/build/ceiling enforcement, and parent-order symmetry).

use ed25519_dalek::SigningKey;
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{Descriptor, DocumentLog};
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
    let left_pm = sample_pm(left_txt);
    let right_pm = sample_pm(right_txt);

    let (desc, w_base) = NoteWitness::create(signer, &template, &base_pm, nonce)
        .map_err(|err| format!("create: {err}"))?;
    let doc_id = desc.id().map_err(|err| format!("doc id: {err}"))?;
    let s_base = log
        .save_verified(&desc, &[], None, &base_pm, &w_base, owner_vk, |_, _, _| Ok(()))
        .map_err(|err| format!("save base: {err}"))?;

    let w_left = NoteWitness::revise(signer, &desc, vec![s_base.head.clone()], None, &left_pm)
        .map_err(|err| format!("revise left: {err}"))?;
    let s_left = log
        .save_verified(
            &desc,
            std::slice::from_ref(&s_base.head),
            None,
            &left_pm,
            &w_left,
            owner_vk,
            |_, _, _| Ok(()),
        )
        .map_err(|err| format!("save left: {err}"))?;

    let w_right = NoteWitness::revise(signer, &desc, vec![s_base.head.clone()], None, &right_pm)
        .map_err(|err| format!("revise right: {err}"))?;
    let s_right = log
        .save_verified(
            &desc,
            std::slice::from_ref(&s_base.head),
            None,
            &right_pm,
            &w_right,
            owner_vk,
            |_, _, _| Ok(()),
        )
        .map_err(|err| format!("save right: {err}"))?;

    Ok((desc, doc_id, s_base.head, s_left.head, s_right.head))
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
