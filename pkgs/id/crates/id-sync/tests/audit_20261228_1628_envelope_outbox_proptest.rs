//! Property-based audit suite for `id_sync::envelope_outbox` (Run 1628).
//!
//! Covers `Outbox` durability, state-machine transitions (`enqueue`, `due`, `record`,
//! `withdraw`), backoff monotonicity and `MAX_ATTEMPTS` -> `Finish::GaveUp` exhaustion,
//! torn-tail crash recovery on `Outbox::open`, `check_target` validation, `Finish` JSON
//! round-trips, and `pending_count() + finished_count() == len()` invariants.

use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Entry, Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use iroh_base::SecretKey;
use proptest::prelude::*;
use tempfile::TempDir;

fn valid_target(seed: [u8; 32]) -> String {
    SecretKey::from_bytes(&seed).public().to_string()
}

fn sample_envelope(id: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: "00".repeat(32),
        to: "11".repeat(32),
        audience: "22".repeat(32),
        id: id.to_owned(),
        request: None,
        at,
        signature: "33".repeat(64),
    }
}

proptest! {
    #[test]
    fn check_target_accepts_any_valid_endpoint_id_and_rejects_garbage(
        seed in any::<[u8; 32]>(),
        bad in "[^a-zA-Z0-9]{1,24}",
    ) {
        let target = valid_target(seed);
        let Ok(addr) = check_target(&target) else {
            return Err(TestCaseError::fail("valid EndpointId must pass check_target"));
        };
        prop_assert_eq!(addr.id, SecretKey::from_bytes(&seed).public());
        prop_assert!(check_target(&bad).is_err());
    }

    #[test]
    fn outbox_enqueue_retry_exhaustion_and_reopen_preserves_state(
        seed in any::<[u8; 32]>(),
        env_id in "[a-z0-9_-]{4,24}",
        base_now in 1_000_u64..1_000_000_u64,
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("tempdir must create"));
        };
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(seed);

        let Ok(mut outbox) = Outbox::open(&path) else {
            return Err(TestCaseError::fail("Outbox::open must succeed on missing file"));
        };
        prop_assert!(outbox.is_empty());
        prop_assert_eq!(outbox.len(), 0);
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 0);

        let env = sample_envelope(&env_id, base_now);
        prop_assert_eq!(Payload::Envelope(env.clone()).key(&target), env_id.clone());
        prop_assert!(outbox.enqueue(&target, env.clone()).is_ok());
        // Duplicate enqueue is refused.
        prop_assert!(outbox.enqueue(&target, env).is_err());

        prop_assert_eq!(outbox.len(), 1);
        prop_assert_eq!(outbox.pending_count(), 1);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due(base_now), vec![env_id.clone()]);
        prop_assert_eq!(outbox.due_count(base_now), 1);

        // Drive retries up to MAX_ATTEMPTS - 1 and verify backoff + pending state.
        let mut now = base_now;
        for attempt in 1..MAX_ATTEMPTS {
            prop_assert!(outbox.record(&env_id, now, Outcome::Retry("transient".to_owned())).is_ok());
            let Some(entry) = outbox.entry(&env_id) else {
                return Err(TestCaseError::fail("entry must exist after retry"));
            };
            prop_assert!(!entry.is_finished());
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(entry.next_at > now);
            prop_assert!(!entry.is_due(now));
            prop_assert!(entry.is_due(entry.next_at));
            now = entry.next_at;
        }

        // Final retry reaches MAX_ATTEMPTS and transitions to Finish::GaveUp.
        prop_assert!(outbox.record(&env_id, now, Outcome::Retry("exhausted".to_owned())).is_ok());
        let Some(finished) = outbox.entry(&env_id) else {
            return Err(TestCaseError::fail("entry must exist after GaveUp"));
        };
        prop_assert!(finished.is_finished());
        prop_assert_eq!(finished.finish, Some(Finish::GaveUp));
        prop_assert_eq!(finished.attempts, MAX_ATTEMPTS);
        prop_assert!(!finished.is_due(u64::MAX));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert_eq!(outbox.pending_count() + outbox.finished_count(), outbox.len());

        // Append a torn trailing line (no newline) to simulate crash and verify recovery.
        let Ok(mut file) = OpenOptions::new().append(true).open(&path) else {
            return Err(TestCaseError::fail("journal must open for append"));
        };
        prop_assert!(file.write_all(b"{\"op\":\"queued\",\"truncated").is_ok(), "expected the asserted condition to hold");
        drop(file);

        let Ok(reopened) = Outbox::open(&path) else {
            return Err(TestCaseError::fail("Outbox::open must recover from torn tail"));
        };
        prop_assert_eq!(reopened.len(), outbox.len());
        prop_assert_eq!(reopened.pending_count(), outbox.pending_count());
        prop_assert_eq!(reopened.finished_count(), outbox.finished_count());
        prop_assert_eq!(reopened.entry(&env_id), outbox.entry(&env_id));
    }

    #[test]
    fn outbox_mixed_finishes_and_withdraw_preserve_count_partition(
        seed in any::<[u8; 32]>(),
        actions in prop::collection::vec(0_u8..4_u8, 1..20),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("tempdir must create"));
        };
        let path = dir.path().join("mixed.jsonl");
        let target = valid_target(seed);
        let Ok(mut outbox) = Outbox::open(&path) else {
            return Err(TestCaseError::fail("Outbox::open must succeed"));
        };

        for (idx, action) in actions.into_iter().enumerate() {
            let id = format!("env-{idx:03}");
            prop_assert!(outbox.enqueue(&target, sample_envelope(&id, idx as u64)).is_ok());
            match action {
                0 => {
                    prop_assert!(outbox.record(&id, 100, Outcome::Delivered).is_ok());
                }
                1 => {
                    prop_assert!(outbox.record(&id, 100, Outcome::Refused("nope".to_owned())).is_ok());
                }
                2 => {
                    prop_assert!(outbox.withdraw(&id).is_ok());
                    prop_assert!(outbox.entry(&id).is_none());
                }
                _ => {
                    // Leave pending.
                }
            }
            prop_assert_eq!(
                outbox.pending_count() + outbox.finished_count(),
                outbox.len()
            );
            prop_assert_eq!(outbox.is_empty(), outbox.len() == 0);
        }

        // Withdrawing an unknown ID fails closed.
        prop_assert!(outbox.withdraw("nonexistent-id").is_err());
    }
}

#[test]
fn finish_and_entry_helpers_match_contract() {
    for (variant, expected_json) in [
        (Finish::Delivered, "\"delivered\""),
        (Finish::Refused, "\"refused\""),
        (Finish::GaveUp, "\"gave_up\""),
    ] {
        let encoded = serde_json::to_string(&variant);
        assert_eq!(encoded.ok().as_deref(), Some(expected_json));
        let decoded: Result<Finish, _> = serde_json::from_str(expected_json);
        assert_eq!(decoded.ok(), Some(variant));
    }

    let pending = Entry {
        target: "node".to_owned(),
        payload: Payload::Envelope(sample_envelope("e1", 0)),
        attempts: 0,
        next_at: 50,
        last_error: None,
        finish: None,
    };
    assert!(!pending.is_finished());
    assert!(!pending.is_due(49));
    assert!(pending.is_due(50));
    assert!(pending.is_due(100));

    let done = Entry {
        finish: Some(Finish::Delivered),
        ..pending
    };
    assert!(done.is_finished());
    assert!(!done.is_due(u64::MAX));
    assert!(MAX_ATTEMPTS >= 1);
    assert!(MAX_FINISHED_ENTRIES >= 1);
}
