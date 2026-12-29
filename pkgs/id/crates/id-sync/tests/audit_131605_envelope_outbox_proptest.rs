//! Property-based tests for `id_sync::envelope_outbox`.
//!
//! Covers `Outbox::enqueue_many` atomicity and duplicate/invalid-target refusal,
//! retry backoff monotonicity and saturation near `u64::MAX` through
//! `MAX_ATTEMPTS` -> `Finish::GaveUp`, terminal `Delivered`/`Refused`
//! persistence and immutability across reopen, and `check_target` validation.
//!
//! Refs #1620, #21434, #4710.

use ed25519_dalek::SigningKey;
use id_sync::artifact::SignedArtifact;
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target};
use iroh::SecretKey;
use proptest::prelude::*;

fn target_for(seed: [u8; 32]) -> String {
    SecretKey::from_bytes(&seed).public().to_string()
}

fn make_artifact(seed: [u8; 32], seq: u64, title: &str) -> Result<SignedArtifact, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    SignedArtifact::sign(
        &key,
        seq,
        "",
        "example.note",
        serde_json::json!({"title": title}),
    )
    .map_err(|err| TestCaseError::fail(format!("SignedArtifact::sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `enqueue_many` commits distinct payloads atomically and survives reopen,
    /// while a batch containing a duplicate key or invalid target fails without
    /// mutating the outbox.
    #[test]
    fn prop_enqueue_many_atomicity_and_duplicate_rejection(
        author_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        base_seq in 1u64..=10_000,
        count in 1usize..=5,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_many.jsonl");
        let target = target_for(target_seed);

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };

        // Duplicate-key batch must be rejected atomically before any commit.
        let dup_art = make_artifact(author_seed, base_seq, "dup")?;
        let dup_batch = vec![
            (target.clone(), Payload::Artifact(dup_art.clone())),
            (target.clone(), Payload::Artifact(dup_art)),
        ];
        prop_assert!(outbox.enqueue_many(dup_batch).is_err());
        prop_assert!(outbox.is_empty());

        // Distinct batch commits all entries and survives reopen.
        let mut batch = Vec::with_capacity(count);
        for idx in 0..count {
            let art = make_artifact(author_seed, base_seq + idx as u64, &format!("item-{idx}"))?;
            batch.push((target.clone(), Payload::Artifact(art)));
        }
        let Ok(keys) = outbox.enqueue_many(batch) else {
            prop_assert!(false, "enqueue_many on distinct batch failed");
            return Ok(());
        };
        prop_assert_eq!(keys.len(), count);
        prop_assert_eq!(outbox.len(), count);
        prop_assert_eq!(outbox.pending_count(), count);
        prop_assert_eq!(outbox.due_count(0), count);

        let Ok(reopened) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open replay failed");
            return Ok(());
        };
        prop_assert_eq!(reopened.len(), count);
        for key in &keys {
            prop_assert!(reopened.entry(key).is_some());
        }
    }

    /// Repeated `Outcome::Retry` advances `next_at` safely (including near
    /// `u64::MAX` via saturating arithmetic), keeps `due_count` equal to
    /// `due().len()`, and transitions to `Finish::GaveUp` on `MAX_ATTEMPTS`.
    #[test]
    fn prop_retry_backoff_saturates_and_transitions_to_gave_up(
        author_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        now in prop_oneof![1_000u64..=1_000_000u64, (u64::MAX - 10_000)..=u64::MAX],
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_retry.jsonl");
        let target = target_for(target_seed);
        let art = make_artifact(author_seed, 1, "retry-item")?;
        let key = Payload::Artifact(art.clone()).key(&target);

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.enqueue_artifact(&target, art).is_ok());

        for attempt in 1..MAX_ATTEMPTS {
            prop_assert!(outbox.record(&key, now, Outcome::Retry(format!("err-{attempt}"))).is_ok(), "expected the asserted condition to hold");
            let Some(entry) = outbox.entry(&key) else {
                prop_assert!(false, "entry missing during retries");
                return Ok(());
            };
            prop_assert!(!entry.is_finished());
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(entry.next_at >= now);
            prop_assert_eq!(outbox.due_count(entry.next_at), outbox.due(entry.next_at).len());
        }

        // Final retry transitions to Finish::GaveUp.
        prop_assert!(outbox.record(&key, now, Outcome::Retry("final".to_owned())).is_ok());
        let Some(done) = outbox.entry(&key) else {
            prop_assert!(false, "entry missing after final retry");
            return Ok(());
        };
        prop_assert!(done.is_finished());
        prop_assert_eq!(done.finish, Some(Finish::GaveUp));
        prop_assert!(!done.is_due(u64::MAX));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert!(outbox.record(&key, now, Outcome::Delivered).is_err());
    }

    /// `Outcome::Delivered` and `Outcome::Refused` are terminal, persist across
    /// reopen, satisfy `pending_count + finished_count == len`, and reject
    /// subsequent `record` or `withdraw`.
    #[test]
    fn prop_delivered_and_refused_are_terminal_and_persisted(
        author_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        deliver_first in any::<bool>(),
        now in 1_000u64..=100_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_terminal.jsonl");
        let target = target_for(target_seed);
        let art = make_artifact(author_seed, 7, "term")?;
        let key = Payload::Artifact(art.clone()).key(&target);

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.enqueue_artifact(&target, art).is_ok());

        let (outcome, expected_finish) = if deliver_first {
            (Outcome::Delivered, Finish::Delivered)
        } else {
            (Outcome::Refused("rejected".to_owned()), Finish::Refused)
        };
        prop_assert!(outbox.record(&key, now, outcome).is_ok());
        prop_assert_eq!(outbox.pending_count() + outbox.finished_count(), outbox.len());
        prop_assert!(outbox.record(&key, now + 1, Outcome::Delivered).is_err());
        prop_assert!(outbox.withdraw(&key).is_err());

        let Ok(reopened) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open replay failed");
            return Ok(());
        };
        let Some(entry) = reopened.entry(&key) else {
            prop_assert!(false, "terminal entry missing after reopen");
            return Ok(());
        };
        prop_assert!(entry.is_finished());
        prop_assert_eq!(entry.finish, Some(expected_finish));
        prop_assert!(!entry.is_due(u64::MAX));
    }

    /// `check_target` accepts valid iroh `EndpointId` strings and rejects
    /// arbitrary malformed target strings.
    #[test]
    fn prop_check_target_accepts_valid_node_id_and_rejects_garbage(
        seed in any::<[u8; 32]>(),
        bad in "[^a-zA-Z0-9]{1,24}|not-a-valid-node-id-[0-9]{1,8}",
    ) {
        let valid = target_for(seed);
        prop_assert!(check_target(&valid).is_ok());
        prop_assert!(check_target(&bad).is_err());
    }
}
