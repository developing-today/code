//! Property-based tests for `id_sync::envelope_outbox`.
//!
//! Covers durable `Outbox` artifact enqueue and duplicate refusal across reopen,
//! pre-attempt vs post-attempt `withdraw` semantics, retry backoff and
//! `MAX_ATTEMPTS` transition to `Finish::GaveUp`, terminal `Delivered`/`Refused`
//! idempotency, and crash-truncated journal tail resilience.
//!
//! Refs #4406.

use std::fs::OpenOptions;
use std::io::Write;

use ed25519_dalek::SigningKey;
use id_sync::artifact::SignedArtifact;
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outcome, Outbox, Payload};
use iroh::SecretKey;
use proptest::prelude::*;

fn target(seed: [u8; 32]) -> String {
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

    /// A duplicate artifact enqueue is refused without adding a second entry,
    /// and the original entry survives `Outbox::open` replay.
    #[test]
    fn prop_outbox_duplicate_enqueue_refused_and_persists_across_reopen(
        seed in any::<[u8; 32]>(),
        seq in 1u64..=1_000,
        target_seed in any::<[u8; 32]>(),
        title in "[a-z0-9_-]{1,20}",
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox.jsonl");
        let artifact = make_artifact(seed, seq, &title)?;
        let target = target(target_seed);
        let expected_key = Payload::Artifact(artifact.clone()).key(&target);

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.is_empty());

        prop_assert!(outbox.enqueue_artifact(&target, artifact.clone()).is_ok());
        let duplicate_result = outbox.enqueue_artifact(&target, artifact);
        match duplicate_result {
            Ok(()) => prop_assert!(false, "duplicate artifact enqueue must be refused"),
            Err(error) => {
                let error_text = format!("{error:#}");
                prop_assert!(error_text.contains("already queued"));
            }
        }
        prop_assert_eq!(outbox.len(), 1);
        prop_assert_eq!(outbox.pending_count(), 1);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due(0), vec![expected_key.clone()]);

        let Ok(reopened) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open replay failed");
            return Ok(());
        };
        prop_assert_eq!(reopened.len(), 1);
        prop_assert_eq!(reopened.pending_count(), 1);
        prop_assert!(reopened.entry(&expected_key).is_some());
    }

    /// `withdraw` removes an unattempted entry cleanly and persists the removal,
    /// but refuses to withdraw an entry that has already been attempted.
    #[test]
    fn prop_outbox_withdraw_before_attempt_succeeds_and_fails_after_attempt(
        seed in any::<[u8; 32]>(),
        now in 1_000u64..=100_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_withdraw.jsonl");
        let art1 = make_artifact(seed, 1, "before-attempt")?;
        let art2 = make_artifact(seed, 2, "after-attempt")?;
        let key1 = Payload::Artifact(art1.clone()).key(&target(seed));
        let key2 = Payload::Artifact(art2.clone()).key(&target(seed));

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.enqueue_artifact(&target(seed), art1).is_ok());
        prop_assert!(outbox.enqueue_artifact(&target(seed), art2).is_ok());

        // Unattempted entry can be withdrawn.
        prop_assert!(outbox.withdraw(&key1).is_ok());
        prop_assert!(outbox.entry(&key1).is_none());

        // Attempted entry cannot be withdrawn.
        prop_assert!(outbox.record(&key2, now, Outcome::Retry("transient".to_owned())).is_ok());
        prop_assert!(outbox.withdraw(&key2).is_err());
        prop_assert!(outbox.entry(&key2).is_some());

        let Ok(reopened) = Outbox::open(&path) else {
            prop_assert!(false, "reopen failed");
            return Ok(());
        };
        prop_assert!(reopened.entry(&key1).is_none());
        prop_assert!(reopened.entry(&key2).is_some());
    }

    /// Recording `Outcome::Retry` schedules future backoff and transitions to
    /// `Finish::GaveUp` on the `MAX_ATTEMPTS`-th failure.
    #[test]
    fn prop_outbox_retry_backoff_and_gave_up_at_max_attempts(
        seed in any::<[u8; 32]>(),
        t0 in 1_000u64..=50_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_retry.jsonl");
        let art = make_artifact(seed, 1, "retry-test")?;
        let key = Payload::Artifact(art.clone()).key(&target(seed));

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.enqueue_artifact(&target(seed), art).is_ok());

        let mut now = t0;
        for attempt in 1..MAX_ATTEMPTS {
            prop_assert!(outbox.record(&key, now, Outcome::Retry("net err".to_owned())).is_ok());
            let Some(entry) = outbox.entry(&key) else {
                prop_assert!(false, "entry disappeared during retries");
                return Ok(());
            };
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at > now);
            prop_assert!(!entry.is_due(now));
            prop_assert!(entry.is_due(entry.next_at));
            now = entry.next_at;
        }

        // Final retry reaches MAX_ATTEMPTS -> Finish::GaveUp.
        prop_assert!(outbox.record(&key, now, Outcome::Retry("final err".to_owned())).is_ok());
        let Some(final_entry) = outbox.entry(&key) else {
            prop_assert!(false, "entry missing after GaveUp");
            return Ok(());
        };
        prop_assert_eq!(final_entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(final_entry.finish, Some(Finish::GaveUp));
        prop_assert!(final_entry.is_finished());
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        // Further records on a finished entry are rejected.
        prop_assert!(outbox.record(&key, now + 1, Outcome::Delivered).is_err());
    }

    /// Terminal `Delivered` and `Refused` outcomes persist across reopen even
    /// when a crash-truncated partial JSON line sits at the end of the file.
    #[test]
    fn prop_outbox_terminal_outcomes_and_truncated_tail_ignored(
        seed in any::<[u8; 32]>(),
        delivered in any::<bool>(),
        now in 1_000u64..=100_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let path = dir.path().join("outbox_crash.jsonl");
        let art = make_artifact(seed, 9, "crash-tail")?;
        let key = Payload::Artifact(art.clone()).key(&target(seed));

        let Ok(mut outbox) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed");
            return Ok(());
        };
        prop_assert!(outbox.enqueue_artifact(&target(seed), art).is_ok());
        let outcome = if delivered {
            Outcome::Delivered
        } else {
            Outcome::Refused("rejected".to_owned())
        };
        prop_assert!(outbox.record(&key, now, outcome).is_ok());

        // Simulate a partial un-flushed JSON line from a crash.
        let Ok(mut f) = OpenOptions::new().append(true).open(&path) else {
            prop_assert!(false, "open for append failed");
            return Ok(());
        };
        prop_assert!(f.write_all(b"{\"op\":\"queued\",\"target\":\"partial").is_ok(), "partial write should succeed");
        drop(f);

        let Ok(reopened) = Outbox::open(&path) else {
            prop_assert!(false, "Outbox::open failed with truncated tail");
            return Ok(());
        };
        let Some(entry) = reopened.entry(&key) else {
            prop_assert!(false, "committed entry lost after truncated tail");
            return Ok(());
        };
        let expected_finish = if delivered {
            Finish::Delivered
        } else {
            Finish::Refused
        };
        prop_assert_eq!(entry.finish, Some(expected_finish));
        prop_assert_eq!(reopened.pending_count(), 0);
        prop_assert_eq!(reopened.finished_count(), 1);
    }
}
