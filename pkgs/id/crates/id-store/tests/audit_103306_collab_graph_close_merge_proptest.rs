//! Property-based audit tests for `id_store::collab_graph::close::merge`
//! (`MergeChange`, `MergeAuthority`, `DocumentLog::save_verified_merge` fail-closed
//! signer, witness-receipt, and document-state invariants).

use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::witness::merge::MergeAuthority;
use id_store::collab_graph::{Descriptor, DocumentLog, MergeChange};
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

fn make_template(
    origin_bytes: [u8; 32],
    owner_bytes: [u8; 32],
    build_bytes: [u8; 32],
    mode_idx: u8,
) -> Result<Descriptor, String> {
    let mode = match mode_idx % 4 {
        0 => "rich",
        1 => "markdown",
        2 => "plain",
        _ => "raw",
    };
    Descriptor::new(
        &hex64(origin_bytes),
        "namespace",
        &graph_id(owner_bytes),
        mode,
        &graph_id(build_bytes),
        "public",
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

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_save_verified_merge_rejects_wrong_signer(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        merged_at in 0_u64..10_000_000_000,
    ) {
        prop_assume!(key_a != key_b);
        let signer_a = SigningKey::from_bytes(&key_a);
        let signer_b = SigningKey::from_bytes(&key_b);
        // MergeChange::signer is the dalek key, independently matched to
        // the namespace owner (src/collab_graph/close/merge.rs:15-17;
        // production's own test collab_divergence.rs:427 does the same).
        let signer_b_dalek = ed25519_dalek::SigningKey::from_bytes(&key_b);
        let owner_a = *signer_a.verifying_key().as_bytes();
        let owner_b = *signer_b.verifying_key().as_bytes();
        prop_assume!(owner_a != owner_b);

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("merge_wrong_signer.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 0)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm("merge-body");
        let (desc, witness) = NoteWitness::create(&signer_a, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let build = desc.editor.build.clone();
        let auth = MergeAuthority {
            owner: owner_a,
            ceiling: "sensitive",
            build: &build,
        };
        let change = MergeChange {
            signer: &signer_b_dalek,
            merged_at,
            expected_head: None,
        };
        let parents = [witness.head(), witness.head()];
        let res = log.save_verified_merge(
            &desc,
            &parents,
            &pm,
            &witness,
            &auth,
            change,
            |_| true,
            |_, _| Err(anyhow::anyhow!("replay must not run")),
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_save_verified_merge_rejects_non_merge_witness(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
        merged_at in 0_u64..10_000_000_000,
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let signer_dalek = ed25519_dalek::SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("merge_no_receipt.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 1)
            .map_err(TestCaseError::fail)?;
        let pm1 = sample_pm("v1");
        let pm2 = sample_pm("v2");
        let (desc, w1) = NoteWitness::create(&signer, &template, &pm1, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let s1 = log
            .save_verified(&desc, &[], None, &pm1, &w1, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save v1: {err}")))?;
        let w2 = NoteWitness::revise(&signer, &desc, vec![s1.head.clone()], None, &pm2)
            .map_err(|err| TestCaseError::fail(format!("revise: {err}")))?;

        let build = desc.editor.build.clone();
        let auth = MergeAuthority {
            owner: owner_vk,
            ceiling: "sensitive",
            build: &build,
        };
        let change = MergeChange {
            signer: &signer_dalek,
            merged_at,
            expected_head: None,
        };
        let parents = [s1.head.clone(), s1.head];
        let res = log.save_verified_merge(
            &desc,
            &parents,
            &pm2,
            &w2,
            &auth,
            change,
            |_| true,
            |_, _| Err(anyhow::anyhow!("replay must not run")),
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_save_verified_merge_rejects_tampered_pm(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let signer_dalek = ed25519_dalek::SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("merge_tamper_pm.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 2)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm("original");
        let tampered = sample_pm("tampered");
        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let build = desc.editor.build.clone();
        let auth = MergeAuthority {
            owner: owner_vk,
            ceiling: "sensitive",
            build: &build,
        };
        let change = MergeChange {
            signer: &signer_dalek,
            merged_at: 1_700_000_000_000,
            expected_head: None,
        };
        let parents = [witness.head(), witness.head()];
        let res = log.save_verified_merge(
            &desc,
            &parents,
            &tampered,
            &witness,
            &auth,
            change,
            |_| true,
            |_, _| Err(anyhow::anyhow!("replay must not run")),
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_merge_change_copy_preserves_fields(
        key_bytes in any::<[u8; 32]>(),
        merged_at in any::<u64>(),
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let signer_dalek = ed25519_dalek::SigningKey::from_bytes(&key_bytes);
        let change = MergeChange {
            signer: &signer_dalek,
            merged_at,
            expected_head: None,
        };
        let copied = change;
        prop_assert_eq!(copied.merged_at, merged_at);
        prop_assert_eq!(copied.expected_head, None);
        let copied_vk = copied.signer.verifying_key();
        let signer_vk = signer.verifying_key();
        prop_assert_eq!(copied_vk.as_bytes(), signer_vk.as_bytes());
    }

    #[test]
    fn prop_save_verified_merge_rejects_unknown_document(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        origin_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        build_bytes in any::<[u8; 32]>(),
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let signer_dalek = ed25519_dalek::SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("merge_unknown.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let template = make_template(origin_bytes, owner_bytes, build_bytes, 3)
            .map_err(TestCaseError::fail)?;
        let pm = sample_pm("unknown-doc");
        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;

        let build = desc.editor.build.clone();
        let auth = MergeAuthority {
            owner: owner_vk,
            ceiling: "sensitive",
            build: &build,
        };
        let change = MergeChange {
            signer: &signer_dalek,
            merged_at: 1_700_000_000_000,
            expected_head: None,
        };
        let parents = [witness.head(), witness.head()];
        let res = log.save_verified_merge(
            &desc,
            &parents,
            &pm,
            &witness,
            &auth,
            change,
            |_| true,
            |_, _| Err(anyhow::anyhow!("replay must not run")),
        );
        prop_assert!(res.is_err());
    }
}
