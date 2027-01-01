//! Cross-module property-based tests for the `id-sync` signed artifact log,
//! friend envelope signing, and persistent outbox delivery pipeline
//! (`artifact` + `envelope` + `envelope_outbox`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{ArtifactLog, Document, Kind, Stored, Tag};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, Outbox, Outcome, Payload};
use proptest::prelude::*;
use tempfile::tempdir;

const BASE_AT_MS: u64 = 1_763_500_000_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(53));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(19).wrapping_add(11);
    SigningKey::from_bytes(&bytes)
}

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_artifact_log_chain_pagination_and_replication(
        author_seed in 1u8..=40u8,
        doc_count in 1usize..=6usize,
        label_suffix in 1u32..=1_000u32,
    ) {
        let dir = tempdir().expect("tempdir");
        let author_key = key_from_seed(author_seed);
        let author_id = hex_of(&author_key.verifying_key().to_bytes());

        let mut src_log = ArtifactLog::open(&dir.path().join("src.jsonl")).expect("open src");
        let mut dst_log = ArtifactLog::open(&dir.path().join("dst.jsonl")).expect("open dst");

        let mut first_hash = String::new();
        for idx in 0..doc_count {
            let kind = Kind::Document(Document {
                media_type: "application/json".to_owned(),
                content: serde_json::json!({ "idx": idx, "suffix": label_suffix }),
            });
            let signed = src_log.sign(&author_key, &kind).expect("sign doc");
            prop_assert!(signed.verify().is_ok());
            if idx == 0 {
                first_hash = signed.hash.clone();
            }
            let stored = src_log.insert(signed).expect("insert src");
            prop_assert_eq!(stored, Stored::New);
        }

        // Attach a Tag referencing the first document.
        let tag_kind = Kind::Tag(Tag {
            subject: first_hash,
            name: "audit".to_owned(),
            value: Some(format!("v-{label_suffix}")),
        });
        let signed_tag = src_log.sign(&author_key, &tag_kind).expect("sign tag");
        prop_assert!(signed_tag.verify().is_ok());
        prop_assert_eq!(src_log.insert(signed_tag).expect("insert tag"), Stored::New);

        let expected_head = (doc_count + 1) as u64;
        prop_assert_eq!(src_log.head_seq(&author_id), expected_head);

        // Paginate from seq 0 into destination log; second pass is idempotent Duplicate.
        let page = src_log.page(&author_id, 0);
        prop_assert_eq!(page.len(), doc_count + 1);
        for art in &page {
            prop_assert_eq!(dst_log.insert(art.clone()).expect("dst insert"), Stored::New);
        }
        prop_assert_eq!(dst_log.head_seq(&author_id), expected_head);
        for art in &page {
            prop_assert_eq!(dst_log.insert(art.clone()).expect("dst dup"), Stored::Duplicate);
        }
    }

    #[test]
    fn prop_envelope_and_artifact_outbox_lifecycle_and_dedup(
        sender_seed in 1u8..=40u8,
        recipient_seed in 41u8..=80u8,
        world_seed in 81u8..=120u8,
        retry_count in 1u32..=4u32,
        deliver_at_end in any::<bool>(),
    ) {
        let dir = tempdir().expect("tempdir");
        let sender_key = key_from_seed(sender_seed);
        let recipient_key = key_from_seed(recipient_seed);
        let world_key = key_from_seed(world_seed);

        let sender_id = hex_of(&sender_key.verifying_key().to_bytes());
        let recipient_id = hex_of(&recipient_key.verifying_key().to_bytes());
        let world_id = hex_of(&world_key.verifying_key().to_bytes());

        let env = Envelope::signed(
            &sender_key,
            EnvelopeKind::FriendRequest,
            &sender_id,
            &recipient_id,
            &world_id,
            None,
            BASE_AT_MS,
        )
        .expect("sign friend request");
        prop_assert!(env.verify().is_ok());

        let art_log = ArtifactLog::open(&dir.path().join("art.jsonl")).expect("open art");
        let art = art_log
            .sign(
                &sender_key,
                &Kind::Document(Document {
                    media_type: "text/plain".to_owned(),
                    content: serde_json::json!("hello outbox"),
                }),
            )
            .expect("sign artifact");

        let outbox_path = dir.path().join("outbox.json");
        let mut outbox = Outbox::open(&outbox_path).expect("open outbox");
        let env_key = Payload::Envelope(env.clone()).key(&recipient_id);
        let art_key = Payload::Artifact(art.clone()).key(&recipient_id);

        outbox.enqueue(&recipient_id, env.clone()).expect("enqueue env");
        // Production now fails closed on a duplicate key: enqueue's doc
        // states it "Fails if ... the envelope is already queued"
        // (envelope_outbox.rs:223-225) via the ensure! at
        // envelope_outbox.rs:282 ("{key} is already queued"). The duplicate
        // is refused and the queue is unchanged (still 1 envelope entry).
        let dup_env = outbox.enqueue(&recipient_id, env);
        prop_assert!(dup_env.is_err(), "duplicate enqueue must be refused: {dup_env:?}");
        let dup_text = format!("{:?}", dup_env.unwrap_err());
        prop_assert!(dup_text.contains("already queued"));
        outbox.enqueue_artifact(&recipient_id, art).expect("enqueue art");
        prop_assert_eq!(outbox.pending_count(), 2);
        prop_assert_eq!(outbox.finished_count(), 0);

        // Drive retries on the envelope entry, then finish as Delivered or Refused.
        let mut now = BASE_AT_MS;
        for attempt in 1..=retry_count {
            outbox
                .record(&env_key, now, Outcome::Retry(format!("transient-{attempt}")))
                .expect("record retry");
            let entry = outbox.entry(&env_key).expect("entry exists");
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(!entry.is_finished());
            now = entry.next_at;
        }

        let final_outcome = if deliver_at_end {
            Outcome::Delivered
        } else {
            Outcome::Refused("policy".to_owned())
        };
        outbox
            .record(&env_key, now, final_outcome)
            .expect("record final");

        let finished_entry = outbox.entry(&env_key).expect("finished entry");
        prop_assert!(finished_entry.is_finished());
        prop_assert_eq!(
            finished_entry.finish,
            Some(if deliver_at_end {
                Finish::Delivered
            } else {
                Finish::Refused
            })
        );
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert_eq!(outbox.pending_count(), 1);

        // Withdrawing the pending artifact leaves 0 pending entries and survives reopen.
        outbox.withdraw(&art_key).expect("withdraw art");
        prop_assert_eq!(outbox.pending_count(), 0);

        let reopened = Outbox::open(&outbox_path).expect("reopen outbox");
        prop_assert_eq!(reopened.pending_count(), 0);
        prop_assert_eq!(reopened.finished_count(), 1);
        prop_assert!(reopened.entry(&env_key).expect("persisted env").is_finished());
    }
}
