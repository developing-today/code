//! Property-based audit tests for `id_store::collab_graph` (Refs #32506, #32708, #22834, #4405).
//!
//! Validates durable private graph document invariants across `collab_graph`:
//! - `Descriptor::new` and `Descriptor::id` determinism, schema/mode binding, and classification bounds.
//! - `snapshot_bytes` and `snapshot_id` key-order invariance, field-name validation, and safe-integer bounds.
//! - `DocumentLog` create idempotency, fork/join head disambiguation, classification ceiling, and reopen persistence.
//! - Signed author batches (`sign`/`decode`/`accept`), host vs. author chain continuity, replay idempotency,
//!   and `batch_range` pagination and authorization checks.
//! - `NoteWitness` create/revise/save_verified/verified_snapshot/resume_checkpoint owner isolation.

use anyhow::{Result, bail};
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::{
    Batch, Descriptor, DocumentLog, Session, SignedBatch, Through, snapshot_bytes, snapshot_id,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

const MAX_SAFE_INT: u64 = (1_u64 << 53) - 1;
const CLASSIFICATIONS: [&str; 4] = ["public", "internal", "private", "sensitive"];
const MODES: [&str; 4] = ["rich", "markdown", "plain", "raw"];

fn fail_err<E: std::fmt::Display>(err: E) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn hex64(seed: u8, salt: u8) -> String {
    let mut input = [0_u8; 2];
    input[0] = seed;
    input[1] = salt;
    format!("{}", blake3::hash(&input).to_hex())
}

fn graph_id(seed: u8, salt: u8) -> String {
    format!("content/raw-blake3-256.{}", hex64(seed, salt))
}

fn make_pm_doc(text: &str, version_tag: i64) -> Value {
    json!({
        "type": "doc",
        "attrs": {
            "versionTag": version_tag,
            "label": text
        },
        "content": [
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": text
                    }
                ]
            }
        ]
    })
}

fn encode_step_frame(base: u64, step_count: usize, client: u64, seed: u8) -> Result<Vec<u8>> {
    let mut steps = Vec::with_capacity(step_count);
    for idx in 0..step_count {
        let from = u64::from(seed) + u64::try_from(idx)?;
        let to = from + 1;
        steps.push(json!({
            "stepType": "replace",
            "from": from,
            "to": to
        }));
    }
    Ok(rmp_serde::to_vec(&(1_u64, base, steps, client))?)
}

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_descriptor_validation_determinism_and_classification_bounds(
        origin_seed in any::<u8>(),
        owner_seed in any::<u8>(),
        build_seed in any::<u8>(),
        mode_idx in 0_usize..4,
        class_idx in 0_usize..4,
        is_group in any::<bool>(),
    ) {
        let origin = hex64(origin_seed, 1);
        let owner_id = graph_id(owner_seed, 2);
        let build = graph_id(build_seed, 3);
        let mode = MODES[mode_idx];
        let classification = CLASSIFICATIONS[class_idx];
        let owner_kind = if is_group { "group" } else { "namespace" };

        let created = Descriptor::new(&origin, owner_kind, &owner_id, mode, &build, classification);
        if !is_group && class_idx == 3 {
            // Namespace documents may not carry "sensitive" classification (stamp > 2).
            prop_assert!(created.is_err());
            return Ok(());
        }

        let desc = created.map_err(fail_err)?;
        let expected_schema = if mode == "raw" { "rawSchema" } else { "richSchema" };
        prop_assert_eq!(desc.editor.schema.as_str(), expected_schema);

        let id1 = desc.id().map_err(fail_err)?;
        let id2 = desc.id().map_err(fail_err)?;
        prop_assert_eq!(&id1, &id2);
        let suffix = id1.strip_prefix("content/raw-blake3-256.");
        prop_assert!(suffix.is_some_and(is_lower_hex_64));

        // JSON round-trip preserves descriptor equality and graph file ID.
        let encoded = serde_json::to_vec(&desc).map_err(fail_err)?;
        let decoded: Descriptor = serde_json::from_slice(&encoded).map_err(fail_err)?;
        prop_assert_eq!(&decoded, &desc);
        prop_assert_eq!(decoded.id().map_err(fail_err)?, id1.clone());

        // Distinct origin produces a distinct descriptor graph ID.
        let mut alt = desc.clone();
        alt.origin = hex64(origin_seed.wrapping_add(1), 1);
        prop_assert_ne!(alt.id().map_err(fail_err)?, id1);

        // Mismatched editor schema is rejected.
        let mut bad_schema = desc.clone();
        bad_schema.editor.schema = if mode == "raw" {
            "richSchema".to_owned()
        } else {
            "rawSchema".to_owned()
        };
        prop_assert!(bad_schema.id().is_err());

        // Uppercase origin hex and unknown mode/classification/owner kind are rejected.
        let upper_origin = origin.to_ascii_uppercase();
        if upper_origin != origin {
            prop_assert!(
                Descriptor::new(&upper_origin, owner_kind, &owner_id, mode, &build, classification)
                    .is_err()
            );
        }
        prop_assert!(
            Descriptor::new(&origin, owner_kind, &owner_id, "html", &build, classification).is_err()
        );
        prop_assert!(
            Descriptor::new(&origin, "team", &owner_id, mode, &build, classification).is_err()
        );
        prop_assert!(
            Descriptor::new(&origin, owner_kind, &owner_id, mode, &build, "secret").is_err()
        );
    }

    #[test]
    fn prop_snapshot_bytes_canonical_key_order_and_safe_integer_bounds(
        text in "[a-zA-Z0-9 _.,!?-]{0,64}",
        safe_pos in 0_i64..=1_000_000_i64,
        negate in any::<bool>(),
        extra_val in -500_i64..=500_i64,
    ) {
        let coord = if negate { -safe_pos } else { safe_pos };

        // Construct two semantically identical PM docs with reversed object key insertion orders.
        let mut attrs_a = Map::new();
        attrs_a.insert("alpha_key".to_owned(), json!(coord));
        attrs_a.insert("zeta_key".to_owned(), json!(extra_val));
        attrs_a.insert("mid_label".to_owned(), json!(text));

        let mut attrs_b = Map::new();
        attrs_b.insert("mid_label".to_owned(), json!(text));
        attrs_b.insert("zeta_key".to_owned(), json!(extra_val));
        attrs_b.insert("alpha_key".to_owned(), json!(coord));

        let mut doc_a = Map::new();
        doc_a.insert("type".to_owned(), json!("doc"));
        doc_a.insert("attrs".to_owned(), Value::Object(attrs_a));
        doc_a.insert("content".to_owned(), json!([{"type": "paragraph"}]));

        let mut doc_b = Map::new();
        doc_b.insert("content".to_owned(), json!([{"type": "paragraph"}]));
        doc_b.insert("attrs".to_owned(), Value::Object(attrs_b));
        doc_b.insert("type".to_owned(), json!("doc"));

        let val_a = Value::Object(doc_a);
        let val_b = Value::Object(doc_b);

        let bytes_a = snapshot_bytes(&val_a).map_err(fail_err)?;
        let bytes_b = snapshot_bytes(&val_b).map_err(fail_err)?;
        prop_assert_eq!(&bytes_a, &bytes_b);

        let id_a = snapshot_id(&val_a).map_err(fail_err)?;
        let id_b = snapshot_id(&val_b).map_err(fail_err)?;
        prop_assert_eq!(&id_a, &id_b);
        let expected_id = format!("content/raw-blake3-256.{}", blake3::hash(&bytes_a).to_hex());
        prop_assert_eq!(id_a, expected_id);

        // Non-"doc" root type is rejected.
        let non_doc = json!({"type": "paragraph", "content": []});
        prop_assert!(snapshot_bytes(&non_doc).is_err());

        // Invalid field names (leading underscore or hyphen) are rejected.
        let bad_field_1 = json!({"type": "doc", "_hidden": 1});
        let bad_field_2 = json!({"type": "doc", "bad-key": 1});
        prop_assert!(snapshot_bytes(&bad_field_1).is_err());
        prop_assert!(snapshot_bytes(&bad_field_2).is_err());

        // Safe integer boundary: +/- (2^53 - 1) succeeds, +/- 2^53 fails.
        let max_safe_i64 = i64::try_from(MAX_SAFE_INT).map_err(fail_err)?;
        let at_bound = json!({"type": "doc", "pos": max_safe_i64, "neg": -max_safe_i64});
        prop_assert!(snapshot_bytes(&at_bound).is_ok());

        let over_bound = json!({"type": "doc", "pos": max_safe_i64 + 1});
        let under_bound = json!({"type": "doc", "neg": -(max_safe_i64 + 1)});
        prop_assert!(snapshot_bytes(&over_bound).is_err());
        prop_assert!(snapshot_bytes(&under_bound).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_document_log_create_fork_join_and_classification_ceiling(
        seed in any::<u8>(),
        mode_idx in 0_usize..4,
        ns_class_idx in 0_usize..3,
        text_root in "[a-zA-Z0-9 ]{1,24}",
        text_a in "[a-zA-Z0-9 ]{1,24}",
        text_b in "[a-zA-Z0-9 ]{1,24}",
        text_merge in "[a-zA-Z0-9 ]{1,24}",
    ) {
        let dir = tempfile::tempdir().map_err(fail_err)?;
        let path = dir.path().join("collab.redb");
        let log = DocumentLog::open(&path).map_err(fail_err)?;

        let origin = hex64(seed, 10);
        let owner_id = graph_id(seed, 11);
        let build = graph_id(seed, 12);
        let mode = MODES[mode_idx];
        let classification = CLASSIFICATIONS[ns_class_idx];

        let pm_root = make_pm_doc(&text_root, 0);
        let pm_a = make_pm_doc(&format!("{text_a}-a"), 1);
        let pm_b = make_pm_doc(&format!("{text_b}-b"), 2);
        let pm_merge = make_pm_doc(&format!("{text_merge}-m"), 3);

        // Group documents with private/sensitive classification are refused by DocumentLog::create.
        let group_private = Descriptor::new(&origin, "group", &owner_id, mode, &build, "private")
            .map_err(fail_err)?;
        prop_assert!(log.create(&group_private, &pm_root).is_err());

        let desc = Descriptor::new(&origin, "namespace", &owner_id, mode, &build, classification)
            .map_err(fail_err)?;
        let doc_id = desc.id().map_err(fail_err)?;

        // Create is idempotent on identical content, and rejects conflicting content.
        let snap_root = log.create(&desc, &pm_root).map_err(fail_err)?;
        let snap_root_again = log.create(&desc, &pm_root).map_err(fail_err)?;
        prop_assert_eq!(&snap_root, &snap_root_again);
        prop_assert!(log.create(&desc, &pm_a).is_err());

        // Missing parents on checkpoint is rejected.
        let head_a = hex64(seed, 20);
        let head_b = hex64(seed, 21);
        let head_merge = hex64(seed, 22);
        prop_assert!(log.checkpoint(&doc_id, &head_a, &[], None, &pm_a).is_err());
        // Self-parent is rejected.
        prop_assert!(
            log.checkpoint(&doc_id, &head_a, std::slice::from_ref(&head_a), None, &pm_a).is_err()
        );

        // Two distinct children from origin create an ambiguous fork.
        let snap_a = log
            .checkpoint(&doc_id, &head_a, std::slice::from_ref(&origin), None, &pm_a)
            .map_err(fail_err)?;
        let snap_b = log
            .checkpoint(&doc_id, &head_b, std::slice::from_ref(&origin), None, &pm_b)
            .map_err(fail_err)?;
        prop_assert_eq!(snap_a.parents, vec![origin.clone()]);
        prop_assert_eq!(snap_b.parents, vec![origin]);
        prop_assert!(log.latest(&doc_id, classification).is_err());

        // Exact snapshot reads still succeed for both forked heads.
        let (_, bytes_a) = log.snapshot(&doc_id, &head_a, classification).map_err(fail_err)?;
        let (_, bytes_b) = log.snapshot(&doc_id, &head_b, classification).map_err(fail_err)?;
        prop_assert_eq!(bytes_a, snapshot_bytes(&pm_a).map_err(fail_err)?);
        prop_assert_eq!(bytes_b, snapshot_bytes(&pm_b).map_err(fail_err)?);

        // Duplicate parent in join is rejected.
        prop_assert!(
            log.checkpoint(&doc_id, &head_merge, &[head_a.clone(), head_a.clone()], None, &pm_merge)
                .is_err()
        );

        // Explicit join resolves head ambiguity.
        let snap_merge = log
            .checkpoint(&doc_id, &head_merge, &[head_a, head_b], None, &pm_merge)
            .map_err(fail_err)?;
        prop_assert_eq!(snap_merge.snapshot.clone(), snapshot_id(&pm_merge).map_err(fail_err)?);

        // Classification ceiling enforcement across all 4 levels.
        for (idx, &ceil) in CLASSIFICATIONS.iter().enumerate() {
            let desc_res = log.descriptor(&doc_id, ceil);
            let latest_res = log.latest(&doc_id, ceil);
            if idx < ns_class_idx {
                prop_assert!(desc_res.is_err());
                prop_assert!(latest_res.is_err());
            } else {
                prop_assert_eq!(desc_res.map_err(fail_err)?, desc.clone());
                let (got_snap, got_bytes) = latest_res.map_err(fail_err)?;
                prop_assert_eq!(got_snap, snap_merge.clone());
                prop_assert_eq!(got_bytes, snapshot_bytes(&pm_merge).map_err(fail_err)?);
            }
        }

        // Reopening with open_existing preserves descriptor and latest snapshot.
        drop(log);
        let reopened = DocumentLog::open_existing(&path).map_err(fail_err)?;
        let (reopened_snap, reopened_bytes) =
            reopened.latest(&doc_id, classification).map_err(fail_err)?;
        prop_assert_eq!(reopened_snap, snap_merge);
        prop_assert_eq!(reopened_bytes, snapshot_bytes(&pm_merge).map_err(fail_err)?);
    }

    #[test]
    fn prop_signed_batches_interleaving_replay_and_batch_range_bounds(
        seed in any::<u8>(),
        author_choices in prop::collection::vec(any::<bool>(), 1..=5),
        step_counts in prop::collection::vec(1_usize..=4, 5),
        client_id in 1_u64..=100_000_u64,
        page_limit in 0_usize..=5,
    ) {
        let dir = tempfile::tempdir().map_err(fail_err)?;
        let path = dir.path().join("batches.redb");
        let log = DocumentLog::open(&path).map_err(fail_err)?;

        let desc = Descriptor::new(
            &hex64(seed, 30),
            "namespace",
            &graph_id(seed, 31),
            "rich",
            &graph_id(seed, 32),
            "private",
        )
        .map_err(fail_err)?;
        let doc_id = desc.id().map_err(fail_err)?;
        log.create(&desc, &make_pm_doc("init", 0)).map_err(fail_err)?;

        let session = Session {
            doc: doc_id,
            session: format!("sess-{seed}"),
            host: hex64(seed, 33),
            initial_head: desc.origin,
            initial_version: 0,
        };
        let alice = SigningKey::from_bytes(&[seed.wrapping_add(1); 32]);
        let bob = SigningKey::from_bytes(&[seed.wrapping_add(2); 32]);
        let auth_alice = graph_id(seed, 40);
        let auth_bob = graph_id(seed, 41);

        let mut expected_version = 0_u64;
        let mut expected_prev_host: Option<String> = None;
        let mut alice_seq = 0_u64;
        let mut alice_prev: Option<String> = None;
        let mut bob_seq = 0_u64;
        let mut bob_prev: Option<String> = None;
        let mut accepted_pairs: Vec<(Batch, SignedBatch)> = Vec::new();

        for (host_idx, &use_bob) in author_choices.iter().enumerate() {
            let count = step_counts[host_idx];
            let frame = encode_step_frame(expected_version, count, client_id, seed)
                .map_err(fail_err)?;
            let (signer, authority) = if use_bob {
                (&bob, auth_bob.as_str())
            } else {
                (&alice, auth_alice.as_str())
            };

            let signed = log.sign(&session, signer, authority, &frame).map_err(fail_err)?;
            let (decoded_batch, decoded_steps, decoded_client) =
                signed.decode().map_err(fail_err)?;
            prop_assert_eq!(decoded_client, client_id);
            prop_assert_eq!(decoded_steps.len(), count);
            prop_assert_eq!(decoded_batch.base_version, expected_version);
            prop_assert_eq!(decoded_batch.steps, u64::try_from(count).map_err(fail_err)?);
            prop_assert_eq!(
                decoded_batch.through().version,
                expected_version + u64::try_from(count).map_err(fail_err)?
            );

            // Unauthorized accept commits nothing.
            prop_assert!(log.accept(&session, &signed, |_| false, |_| Ok(())).is_err());

            // Authorized accept advances both host and per-author chains.
            let accepted = log
                .accept(&session, &signed, |b| b.authority == authority, |steps| {
                    if steps.len() != count {
                        bail!("unexpected step count");
                    }
                    Ok(())
                })
                .map_err(fail_err)?;

            prop_assert_eq!(accepted.sequence, u64::try_from(host_idx).map_err(fail_err)?);
            prop_assert_eq!(&accepted.previous_batch, &expected_prev_host);

            if use_bob {
                prop_assert_eq!(accepted.author_sequence, bob_seq);
                prop_assert_eq!(&accepted.backlink, &bob_prev);
                bob_seq += 1;
                bob_prev = Some(accepted.operation.clone());
            } else {
                prop_assert_eq!(accepted.author_sequence, alice_seq);
                prop_assert_eq!(&accepted.backlink, &alice_prev);
                alice_seq += 1;
                alice_prev = Some(accepted.operation.clone());
            }

            // Duplicate replay returns the exact accepted batch without re-running validator.
            let replayed = log
                .accept(&session, &signed, |b| b.authority == authority, |_| {
                    bail!("validator must not run on exact duplicate replay")
                })
                .map_err(fail_err)?;
            prop_assert_eq!(&replayed, &accepted);

            expected_prev_host = Some(accepted.operation.clone());
            expected_version += u64::try_from(count).map_err(fail_err)?;
            accepted_pairs.push((accepted, signed));
        }

        let tip_through = accepted_pairs
            .last()
            .map(|(b, _)| b.through())
            .ok_or_else(|| TestCaseError::fail("expected non-empty accepted batches"))?;

        // Limit > 32 is rejected; None tip is rejected once batches exist.
        prop_assert!(
            log.batch_range(&session, "private", None, Some(&tip_through), 33, |_| true).is_err()
        );
        prop_assert!(log.batch_range(&session, "private", None, None, 1, |_| true).is_err());

        // Range from start honors page_limit.
        let page = log
            .batch_range(&session, "private", None, Some(&tip_through), page_limit, |_| true)
            .map_err(fail_err)?;
        let expected_len = accepted_pairs.len().min(page_limit);
        prop_assert_eq!(page.len(), expected_len);
        prop_assert_eq!(&page[..], &accepted_pairs[..expected_len]);

        // Range after the first batch returns the exact suffix.
        let first_through = accepted_pairs[0].0.through();
        let suffix = log
            .batch_range(
                &session,
                "private",
                Some(&first_through),
                Some(&tip_through),
                32,
                |_| true,
            )
            .map_err(fail_err)?;
        prop_assert_eq!(&suffix[..], &accepted_pairs[1..]);

        // Historical authority failure on cursor or returned batch rejects the range query.
        prop_assert!(
            log.batch_range(
                &session,
                "private",
                Some(&first_through),
                Some(&tip_through),
                32,
                |_| false,
            )
            .is_err()
        );

        // Full stream matches after reopen.
        drop(log);
        let reopened = DocumentLog::open_existing(&path).map_err(fail_err)?;
        let full = reopened.batches(&session, "private").map_err(fail_err)?;
        prop_assert_eq!(full, accepted_pairs);
    }

    #[test]
    fn prop_note_witness_create_revise_and_owner_isolation(
        owner_seed in any::<u8>(),
        nonce in any::<[u8; 32]>(),
        mode_idx in 0_usize..4,
        class_idx in 0_usize..3,
        body_v0 in "[a-zA-Z0-9 ]{1,24}",
        body_v1 in "[a-zA-Z0-9 ]{1,24}",
    ) {
        let dir = tempfile::tempdir().map_err(fail_err)?;
        let path = dir.path().join("witness.redb");
        let log = DocumentLog::open(&path).map_err(fail_err)?;

        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let stranger = SigningKey::from_bytes(&[owner_seed.wrapping_add(1); 32]);
        let owner_bytes = *owner.verifying_key().as_bytes();
        let stranger_bytes = *stranger.verifying_key().as_bytes();

        let template = Descriptor::new(
            &hex64(owner_seed, 50),
            "namespace",
            &graph_id(owner_seed, 51),
            MODES[mode_idx],
            &graph_id(owner_seed, 52),
            CLASSIFICATIONS[class_idx],
        )
        .map_err(fail_err)?;

        let pm0 = make_pm_doc(&body_v0, 0);
        let pm1 = make_pm_doc(&format!("{body_v1}-v1"), 1);

        let (desc, witness0) =
            NoteWitness::create(&owner, &template, &pm0, nonce).map_err(fail_err)?;
        prop_assert_eq!(&desc.origin, &witness0.head());
        prop_assert_eq!(witness0.author().map_err(fail_err)?, owner_bytes);
        prop_assert!(witness0.validate(&desc, &pm0, &[], None, owner_bytes).is_ok());
        prop_assert!(witness0.validate(&desc, &pm0, &[], None, stranger_bytes).is_err());

        let doc_id = desc.id().map_err(fail_err)?;
        let snap0 = log
            .save_verified(&desc, &[], None, &pm0, &witness0, owner_bytes, |_, _, _| Ok(()))
            .map_err(fail_err)?;

        let (got_snap0, got_bytes0) = log
            .verified_snapshot(&doc_id, None, owner_bytes, &desc.classification)
            .map_err(fail_err)?;
        prop_assert_eq!(&got_snap0, &snap0);
        prop_assert_eq!(got_bytes0, snapshot_bytes(&pm0).map_err(fail_err)?);

        // Stranger owner key is refused on verified_snapshot.
        prop_assert!(
            log.verified_snapshot(&doc_id, None, stranger_bytes, &desc.classification).is_err()
        );

        // resume_checkpoint returns Ok(None) for the session's opening head and rejects tampering.
        let session = Session {
            doc: doc_id.clone(),
            session: "w-sess".to_owned(),
            host: hex64(owner_seed, 53),
            initial_head: desc.origin.clone(),
            initial_version: 0,
        };
        let resumed0 = log
            .resume_checkpoint(&session, &desc.classification, &snap0, Some(owner_bytes))
            .map_err(fail_err)?;
        prop_assert_eq!(resumed0, None);

        let mut tampered_snap = snap0;
        tampered_snap.bytes += 1;
        prop_assert!(
            log.resume_checkpoint(&session, &desc.classification, &tampered_snap, Some(owner_bytes))
                .is_err()
        );

        // Owner revision with witness advances the verified head.
        let witness1 = NoteWitness::revise(
            &owner,
            &desc,
            vec![desc.origin.clone()],
            None,
            &pm1,
        )
        .map_err(fail_err)?;
        let snap1 = log
            .save_verified(
                &desc,
                std::slice::from_ref(&desc.origin),
                None,
                &pm1,
                &witness1,
                owner_bytes,
                |_, _, _| Ok(()),
            )
            .map_err(fail_err)?;

        // Stranger cannot revise on behalf of the namespace owner.
        let bad_witness = NoteWitness::revise(
            &stranger,
            &desc,
            vec![snap1.head.clone()],
            None,
            &pm0,
        )
        .map_err(fail_err)?;
        prop_assert!(
            log.save_verified(
                &desc,
                std::slice::from_ref(&snap1.head),
                None,
                &pm0,
                &bad_witness,
                owner_bytes,
                |_, _, _| Ok(()),
            )
            .is_err()
        );

        // Reopen and verify the revised snapshot is durable under the owner key.
        drop(log);
        let reopened = DocumentLog::open_existing(&path).map_err(fail_err)?;
        let (got_snap1, got_bytes1) = reopened
            .verified_snapshot(&doc_id, None, owner_bytes, &desc.classification)
            .map_err(fail_err)?;
        prop_assert_eq!(got_snap1, snap1);
        prop_assert_eq!(got_bytes1, snapshot_bytes(&pm1).map_err(fail_err)?);

        // Constructing a Through with an invalid session does not match any stored checkpoint.
        let bogus_through = Through {
            session: "missing".to_owned(),
            sequence: 0,
            operation: hex64(owner_seed, 54),
            version: 1,
        };
        prop_assert!(
            reopened
                .checkpoint(
                    &doc_id,
                    &hex64(owner_seed, 55),
                    std::slice::from_ref(&desc.origin),
                    Some(bogus_through),
                    &pm0,
                )
                .is_err()
        );
    }
}
