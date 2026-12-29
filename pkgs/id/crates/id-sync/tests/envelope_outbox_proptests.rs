//! Property-based tests for `id_sync::envelope_outbox`.
//!
//! Covers durable artifact enqueue idempotency, retry backoff and `MAX_ATTEMPTS`
//! exhaustion to `Finish::GaveUp`, `Finish::Delivered` / `Finish::Refused`
//! terminal transitions, `withdraw`, and `check_target` validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{DOCUMENT, Document, Kind, SignedArtifact};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_artifact(seed: u8, seq: u64, text: &str) -> SignedArtifact {
    let kind = Kind::Document(Document {
        media_type: "application/json".to_owned(),
        content: serde_json::json!({ "text": text }),
    });
    let (wire, body) = kind.encode().unwrap();
    assert_eq!(wire, DOCUMENT);
    SignedArtifact::sign(&key(seed), seq, "", wire, body).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_outbox_enqueue_dedup_and_terminal_outcomes(
        seed in 1u8..=250,
        target_seed in any::<[u8; 32]>(),
        text in "[a-zA-Z0-9 _-]{1,24}",
        deliver in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let mut outbox = Outbox::open(&path).unwrap();
        let target: String = SigningKey::from_bytes(&target_seed).verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();

        let art = make_artifact(seed, 1, &text);
        let id = Payload::Artifact(art.clone()).key(&target);

        // Production enqueue now fails closed on a duplicate key
        // (envelope_outbox.rs:241/269 ensure! "{key} is already queued");
        // the queue still holds exactly 1 entry.
        outbox.enqueue_artifact(&target, art.clone()).unwrap();
        let dup = outbox.enqueue_artifact(&target, art);
        prop_assert!(dup.is_err(), "duplicate enqueue must be refused: {dup:?}");
        prop_assert_eq!(outbox.entries().count(), 1);
        prop_assert!(outbox.due(0).contains(&id));

        // Record either Delivered or Refused -> terminal and no longer due.
        let outcome = if deliver {
            Outcome::Delivered
        } else {
            Outcome::Refused("rejected".to_owned())
        };
        outbox.record(&id, 100, outcome).unwrap();

        let entry = outbox.entry(&id).expect("entry must remain recorded");
        let expected_finish = if deliver {
            Finish::Delivered
        } else {
            Finish::Refused
        };
        prop_assert_eq!(entry.finish, Some(expected_finish));
        prop_assert!(!outbox.due(10_000).contains(&id));

        // Reopening from disk preserves the terminal state.
        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.entry(&id).and_then(|e| e.finish), Some(expected_finish));
    }

    #[test]
    fn prop_outbox_retries_exhaust_at_max_attempts_and_withdraw_removes(
        seed in 1u8..=250,
        target_seed in any::<[u8; 32]>(),
        text in "[a-zA-Z0-9]{1,16}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let mut outbox = Outbox::open(&path).unwrap();
        let target: String = SigningKey::from_bytes(&target_seed).verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();

        let art = make_artifact(seed, 1, &text);
        let id = Payload::Artifact(art.clone()).key(&target);
        outbox.enqueue_artifact(&target, art).unwrap();

        let mut now = 1_000u64;
        for attempt in 1..MAX_ATTEMPTS {
            outbox
                .record(&id, now, Outcome::Retry("transient".to_owned()))
                .unwrap();
            let entry = outbox.entry(&id).unwrap();
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert_eq!(entry.finish, None);
            now = entry.next_at;
        }

        // Final attempt exhausts MAX_ATTEMPTS -> GaveUp.
        outbox
            .record(&id, now, Outcome::Retry("final".to_owned()))
            .unwrap();
        let final_entry = outbox.entry(&id).unwrap();
        prop_assert_eq!(final_entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(final_entry.finish, Some(Finish::GaveUp));
        prop_assert!(!outbox.due(now + 100_000).contains(&id));

        // Withdraw removes a second pending artifact completely.
        let art2 = make_artifact(seed.wrapping_add(1).max(1), 1, "withdraw-me");
        let id2 = Payload::Artifact(art2.clone()).key(&target);
        outbox.enqueue_artifact(&target, art2).unwrap();
        prop_assert!(outbox.entry(&id2).is_some());
        outbox.withdraw(&id2).unwrap();
        prop_assert!(outbox.entry(&id2).is_none());
    }
}

proptest! {
    #[test]
    fn prop_check_target_rejects_malformed_targets(
        bad in "[^a-zA-Z0-9]{1,24}|[a-z]{1,12}",
    ) {
        prop_assert!(check_target(&bad).is_err());
    }
}
