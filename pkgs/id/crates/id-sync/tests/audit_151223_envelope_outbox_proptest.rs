//! Property-based audit suite for `id_sync::envelope_outbox` (run 20261226-151223).
//!
//! Covers durable outbox state-machine invariants, retry/backoff monotonicity and
//! saturation, terminal-state transition guards, withdraw semantics, JSONL replay
//! round-trips (including torn-tail truncation), and `due_checked` policy partitioning.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use std::fmt::Write as _;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
use std::fs::OpenOptions;
use std::io::Write as _;
use tempfile::tempdir;

fn make_target(seed: u8) -> String {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    iroh::SecretKey::from_bytes(&bytes).public().to_string()
}

fn make_envelope(seed: u8, at: u64, is_accept: bool) -> Envelope {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    let key = SigningKey::from_bytes(&bytes);
    let from = hex_encode(&key.verifying_key().to_bytes());
    let to = hex_encode(&[seed.wrapping_add(1); 32]);
    let audience = hex_encode(&[seed.wrapping_add(2); 32]);
    let kind = if is_accept {
        EnvelopeKind::FriendAccept
    } else {
        EnvelopeKind::FriendRequest
    };
    let req = if is_accept { Some("req-0001") } else { None };
    Envelope::signed(&key, kind, &from, &to, &audience, req, at).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn enqueue_replay_roundtrip_preserves_entry_and_counts(
        target_seed in 1_u8..=250,
        sender_seed in 1_u8..=250,
        at in any::<u64>(),
        is_accept in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);
        let env = make_envelope(sender_seed, at, is_accept);
        let id = env.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        prop_assert!(outbox.is_empty());
        outbox.enqueue(&target, env.clone()).unwrap();
        prop_assert_eq!(outbox.len(), 1);
        prop_assert_eq!(outbox.pending_count(), 1);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(0), 1);

        // Duplicate enqueue is refused.
        prop_assert!(outbox.enqueue(&target, env).is_err());

        // Reopen replays identical state.
        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.len(), 1);
        prop_assert_eq!(reopened.pending_count(), 1);
        let entry = reopened.entry(&id).unwrap();
        prop_assert_eq!(&entry.target, &target);
        prop_assert_eq!(entry.attempts, 0);
        prop_assert_eq!(entry.next_at, 0);
        prop_assert!(!entry.is_finished());
        prop_assert!(entry.is_due(0));
    }

    #[test]
    fn retry_backoff_saturates_and_gives_up_at_max_attempts(
        target_seed in 1_u8..=250,
        sender_seed in 1_u8..=250,
        base_now in (u64::MAX - 10_000)..=u64::MAX,
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);
        let env = make_envelope(sender_seed, 1_000, false);
        let id = env.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, env).unwrap();

        for step in 1..MAX_ATTEMPTS {
            outbox
                .record(&id, base_now, Outcome::Retry(format!("err-{step}")))
                .unwrap();
            let entry = outbox.entry(&id).unwrap();
            prop_assert_eq!(entry.attempts, step);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at >= base_now);
            // Once attempted, withdraw must fail.
            prop_assert!(outbox.withdraw(&id).is_err());
        }

        // Final retry reaches MAX_ATTEMPTS and transitions to GaveUp.
        outbox
            .record(&id, base_now, Outcome::Retry("final-err".to_owned()))
            .unwrap();
        let finished = outbox.entry(&id).unwrap();
        prop_assert_eq!(finished.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(finished.finish, Some(Finish::GaveUp));
        prop_assert!(finished.is_finished());
        prop_assert!(!finished.is_due(u64::MAX));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);

        // Further recording on a finished entry is refused.
        prop_assert!(outbox.record(&id, base_now, Outcome::Delivered).is_err());

        // Reopen preserves GaveUp terminal state.
        let reopened = Outbox::open(&path).unwrap();
        let re_entry = reopened.entry(&id).unwrap();
        prop_assert_eq!(re_entry.finish, Some(Finish::GaveUp));
        prop_assert_eq!(re_entry.attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn withdraw_unattempted_removes_entry_and_survives_reopen(
        target_seed in 1_u8..=250,
        sender_seed in 1_u8..=250,
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);
        let env = make_envelope(sender_seed, 42, false);
        let id = env.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, env).unwrap();
        outbox.withdraw(&id).unwrap();
        prop_assert!(outbox.is_empty());
        prop_assert!(outbox.entry(&id).is_none());
        // Withdrawing again fails.
        prop_assert!(outbox.withdraw(&id).is_err());

        let reopened = Outbox::open(&path).unwrap();
        prop_assert!(reopened.is_empty());
    }

    #[test]
    fn torn_tail_without_newline_is_dropped_on_reopen(
        target_seed in 1_u8..=250,
        sender_seed in 1_u8..=250,
        garbage in "[a-zA-Z0-9{}:,\" ]{1,48}",
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);
        let env = make_envelope(sender_seed, 99, false);
        let id = env.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, env).unwrap();
        drop(outbox);

        // Append an incomplete trailing line without '\n'.
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(garbage.as_bytes()).unwrap();
        f.sync_all().unwrap();
        drop(f);

        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.len(), 1);
        prop_assert!(reopened.entry(&id).is_some());
    }

    #[test]
    fn due_checked_partitions_due_entries_disjointly(
        target_seed in 1_u8..=250,
        count in 1_usize..=8,
        allow_even in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);
        let mut outbox = Outbox::open(&path).unwrap();

        let mut batch = Vec::with_capacity(count);
        for i in 0..count {
            let env = make_envelope(u8::try_from(i + 1).unwrap(), u64::try_from(i).unwrap(), false);
            batch.push((target.clone(), Payload::Envelope(env)));
        }
        let keys = outbox.enqueue_many(batch).unwrap();
        prop_assert_eq!(keys.len(), count);

        let (admitted, denied) = outbox.due_checked(0, |entry| {
            let parity = match &entry.payload {
                Payload::Envelope(e) => e.at % 2 == 0,
                Payload::Artifact(_) => false,
            };
            parity == allow_even
        });
        prop_assert_eq!(admitted.len() + denied.len(), count);
        for id in &admitted {
            prop_assert!(!denied.contains(id));
        }
    }

    #[test]
    fn malformed_target_is_rejected(bad in "[g-zG-Z!@#$%^&*() ]{1,32}") {
        prop_assert!(check_target(&bad).is_err());
    }
}

#[test]
fn finished_retention_cap_is_bounded_by_max_finished_entries() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("outbox.jsonl");
    let target = make_target(7);
    let mut outbox = Outbox::open(&path).unwrap();

    for i in 0..(MAX_FINISHED_ENTRIES + 5) {
        let env = make_envelope(11, u64::try_from(i).unwrap(), false);
        let id = env.id.clone();
        outbox.enqueue(&target, env).unwrap();
        outbox.record(&id, 100, Outcome::Delivered).unwrap();
    }
    assert_eq!(outbox.finished_count(), MAX_FINISHED_ENTRIES);
    assert_eq!(outbox.len(), MAX_FINISHED_ENTRIES);

    // Reopen compacts and keeps exactly MAX_FINISHED_ENTRIES.
    let reopened = Outbox::open(&path).unwrap();
    assert_eq!(reopened.finished_count(), MAX_FINISHED_ENTRIES);
    assert_eq!(reopened.len(), MAX_FINISHED_ENTRIES);
}
