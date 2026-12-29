//! Property-based audit tests for `id_store::collab_graph::witness::merge`
//! (`Choice`, `Resolution`, `MergeReceipt`, `ReviewedMerge`, `NoteWitness::merge`,
//! `MergeAuthority`, and `DocumentLog::verified_merge`).

use ed25519_dalek::SigningKey;
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::witness::merge::{
    Choice, MergeAuthority, MergeReceipt, Resolution, ReviewedMerge,
};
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

fn make_descriptor(salt: u64, mode_idx: u8) -> Result<Descriptor, String> {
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
        "public",
    )
    .map_err(|err| format!("descriptor failed: {err}"))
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

fn valid_receipt(salt: u64, res_count: usize) -> MergeReceipt {
    let resolutions = (0..res_count)
        .map(|i| Resolution {
            conflict: tagged_graph_id(100 + u8::try_from(i).unwrap_or(0), salt),
            choice: if i % 2 == 0 {
                Choice::Left
            } else {
                Choice::Right
            },
        })
        .collect();
    MergeReceipt {
        base: tagged_hex64(10, salt),
        objects: [
            tagged_graph_id(20, salt),
            tagged_graph_id(21, salt),
            tagged_graph_id(22, salt),
        ],
        resolutions,
        proof: tagged_graph_id(30, salt),
        target: tagged_graph_id(31, salt),
        catalog: tagged_graph_id(32, salt),
    }
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_note_witness_merge_valid_receipt_produces_verifiable_witness(
        key_bytes in any::<[u8; 32]>(),
        salt in any::<u64>(),
        mode_idx in any::<u8>(),
        res_count in 0_usize..=4,
        body in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let desc = make_descriptor(salt, mode_idx).map_err(TestCaseError::fail)?;
        let parents = [tagged_hex64(11, salt), tagged_hex64(12, salt)];
        let pm = sample_pm(&body);
        let review = ReviewedMerge {
            receipt: valid_receipt(salt, res_count),
            pm: pm.clone(),
        };

        let witness = NoteWitness::merge(&signer, &desc, &parents, &review)
            .map_err(|err| TestCaseError::fail(format!("merge: {err}")))?;
        prop_assert_eq!(witness.head().len(), 64);
        prop_assert_eq!(
            witness.author().map_err(|err| TestCaseError::fail(format!("author: {err}")))?,
            owner_vk
        );
        prop_assert!(witness.validate(&desc, &pm, &parents, None, owner_vk).is_ok());
    }

    #[test]
    fn prop_note_witness_merge_rejects_duplicate_parents_or_base_in_parents(
        key_bytes in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let desc = make_descriptor(salt, 0).map_err(TestCaseError::fail)?;
        let review = ReviewedMerge {
            receipt: valid_receipt(salt, 1),
            pm: sample_pm("bad-parents"),
        };

        let dup_parents = [tagged_hex64(11, salt), tagged_hex64(11, salt)];
        prop_assert!(NoteWitness::merge(&signer, &desc, &dup_parents, &review).is_err());

        let base_as_parent = [review.receipt.base.clone(), tagged_hex64(12, salt)];
        prop_assert!(NoteWitness::merge(&signer, &desc, &base_as_parent, &review).is_err());
    }

    #[test]
    fn prop_note_witness_merge_rejects_duplicate_objects_target_collision_or_dup_resolutions(
        key_bytes in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let signer = SigningKey::from_bytes(&key_bytes);
        let desc = make_descriptor(salt, 1).map_err(TestCaseError::fail)?;
        let parents = [tagged_hex64(11, salt), tagged_hex64(12, salt)];

        let mut dup_obj = valid_receipt(salt, 0);
        dup_obj.objects[1] = dup_obj.objects[0].clone();
        prop_assert!(
            NoteWitness::merge(
                &signer,
                &desc,
                &parents,
                &ReviewedMerge {
                    receipt: dup_obj,
                    pm: sample_pm("dup-obj"),
                }
            )
            .is_err()
        );

        let mut target_in_obj = valid_receipt(salt, 0);
        target_in_obj.target = target_in_obj.objects[2].clone();
        prop_assert!(
            NoteWitness::merge(
                &signer,
                &desc,
                &parents,
                &ReviewedMerge {
                    receipt: target_in_obj,
                    pm: sample_pm("target-in-obj"),
                }
            )
            .is_err()
        );

        let mut dup_res = valid_receipt(salt, 2);
        dup_res.resolutions[1].conflict = dup_res.resolutions[0].conflict.clone();
        prop_assert!(
            NoteWitness::merge(
                &signer,
                &desc,
                &parents,
                &ReviewedMerge {
                    receipt: dup_res,
                    pm: sample_pm("dup-res"),
                }
            )
            .is_err()
        );
    }

    #[test]
    fn prop_reviewed_merge_serde_roundtrip_and_deny_unknown_fields(
        salt in any::<u64>(),
        res_count in 0_usize..=3,
        body in "[a-z0-9]{1,24}",
    ) {
        let review = ReviewedMerge {
            receipt: valid_receipt(salt, res_count),
            pm: sample_pm(&body),
        };
        let json_bytes = serde_json::to_vec(&review)
            .map_err(|err| TestCaseError::fail(format!("json encode: {err}")))?;
        let decoded_json: ReviewedMerge = serde_json::from_slice(&json_bytes)
            .map_err(|err| TestCaseError::fail(format!("json decode: {err}")))?;
        prop_assert_eq!(&decoded_json, &review);

        let mp_bytes = rmp_serde::to_vec(&review)
            .map_err(|err| TestCaseError::fail(format!("msgpack encode: {err}")))?;
        let decoded_mp: ReviewedMerge = rmp_serde::from_slice(&mp_bytes)
            .map_err(|err| TestCaseError::fail(format!("msgpack decode: {err}")))?;
        prop_assert_eq!(&decoded_mp, &review);

        let extra_res_json = json!({
            "conflict": tagged_graph_id(100, salt),
            "choice": "left",
            "unexpected": true
        });
        prop_assert!(serde_json::from_value::<Resolution>(extra_res_json).is_err());
    }

    #[test]
    fn prop_verified_merge_rejects_non_merge_or_unknown_document(
        key_bytes in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        salt in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let log = DocumentLog::open(dir.path().join("verified_merge.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let signer = SigningKey::from_bytes(&key_bytes);
        let owner_vk = *signer.verifying_key().as_bytes();
        let template = make_descriptor(salt, 2).map_err(TestCaseError::fail)?;
        let pm = sample_pm("plain-witness");
        let (desc, witness) = NoteWitness::create(&signer, &template, &pm, nonce)
            .map_err(|err| TestCaseError::fail(format!("create: {err}")))?;
        let doc_id = desc.id().map_err(|err| TestCaseError::fail(format!("doc id: {err}")))?;
        let build = desc.editor.build.clone();
        let auth = MergeAuthority {
            owner: owner_vk,
            ceiling: "sensitive",
            build: &build,
        };

        // Unknown document fails closed.
        prop_assert!(
            log.verified_merge(&doc_id, &witness.head(), &auth, |_| true, |_, _| {
                Err(anyhow::anyhow!("replay must not run"))
            })
            .is_err()
        );

        // Witnessed non-merge origin also fails closed on verified_merge.
        let snap = log
            .save_verified(&desc, &[], None, &pm, &witness, owner_vk, |_, _, _| Ok(()))
            .map_err(|err| TestCaseError::fail(format!("save_verified: {err}")))?;
        prop_assert!(
            log.verified_merge(&doc_id, &snap.head, &auth, |_| true, |_, _| {
                Err(anyhow::anyhow!("replay must not run"))
            })
            .is_err()
        );
    }
}
