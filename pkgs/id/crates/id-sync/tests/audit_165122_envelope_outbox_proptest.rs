//! Property-based audit suite for `id_sync::envelope_outbox`
//! (Run 84, seed `9809ca4b114eb48d`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - Enqueue, duplicate-ID rejection, durable journal replay, and crash-torn
//!   tail truncation on `Outbox::open`.
//! - Retry exponential backoff, saturating `next_at` progression, `MAX_ATTEMPTS`
//!   transition to `Finish::GaveUp`, and terminal immutability.
//! - `withdraw()` for unattempted entries vs. refusal once attempted or finished.
//! - Atomic all-or-nothing `enqueue_many()` validation on malformed targets or
//!   duplicate batch keys.
//! - `due_checked()` exact disjoint partitioning of `due(now)` and `check_target`
//!   rejection of malformed target strings.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target,
};
use iroh::SecretKey;
use proptest::prelude::*;
use tempfile::TempDir;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn valid_target(seed: [u8; 32]) -> String {
    SecretKey::from_bytes(&seed).public().to_string()
}

fn make_envelope(id: &str, from: &str, to: &str, audience: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: from.to_owned(),
        to: to.to_owned(),
        audience: audience.to_owned(),
        id: id.to_owned(),
        request: None,
        at,
        signature: "00".repeat(64),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn enqueue_replay_and_torn_tail_truncation_preserve_state(
        target_seed in arb_id32(),
        ids in prop::collection::btree_set(arb_ident(), 1..=6),
        now in 0u64..=10_000_000u64,
    ) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).unwrap();
        prop_assert!(outbox.is_empty());
        prop_assert_eq!(outbox.len(), 0);

        for id in &ids {
            let env = make_envelope(id, "alice", "bob", "world-1", now);
            outbox.enqueue(&target, env.clone()).unwrap();
            // Duplicate enqueue must fail without changing counts.
            prop_assert!(outbox.enqueue(&target, env).is_err());
        }

        prop_assert_eq!(outbox.len(), ids.len());
        prop_assert_eq!(outbox.pending_count(), ids.len());
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), ids.len());
        prop_assert_eq!(outbox.due(now).len(), ids.len());

        // Simulate crash-torn trailing line without newline.
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"{\"op\":\"queued\",\"truncated\":true").unwrap();
        f.flush().unwrap();
        drop(f);

        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.len(), ids.len());
        prop_assert_eq!(reopened.pending_count(), ids.len());
        for id in &ids {
            let entry = reopened.entry(id).unwrap();
            prop_assert_eq!(&entry.target, &target);
            prop_assert_eq!(entry.attempts, 0);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.is_due(now));
        }
    }

    #[test]
    fn retries_advance_backoff_until_max_attempts_gives_up_and_locks_entry(
        target_seed in arb_id32(),
        id in arb_ident(),
        start_now in 0u64..=1_000_000_000u64,
    ) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, make_envelope(&id, "alice", "bob", "w1", start_now)).unwrap();

        let mut cur_now = start_now;
        for step in 1..MAX_ATTEMPTS {
            outbox.record(&id, cur_now, Outcome::Retry(format!("err-{step}"))).unwrap();
            let e = outbox.entry(&id).unwrap();
            prop_assert_eq!(e.attempts, step);
            prop_assert!(!e.is_finished());
            prop_assert!(e.next_at > cur_now);
            prop_assert!(!e.is_due(cur_now));
            prop_assert!(e.is_due(e.next_at));
            let next_at = e.next_at;
            // Once attempted, withdraw must be refused.
            prop_assert!(outbox.withdraw(&id).is_err());
            cur_now = next_at;
        }

        // Final retry hits MAX_ATTEMPTS -> Finish::GaveUp.
        outbox.record(&id, cur_now, Outcome::Retry("final-err".to_owned())).unwrap();
        let fin = outbox.entry(&id).unwrap();
        prop_assert_eq!(fin.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(fin.finish, Some(Finish::GaveUp));
        prop_assert!(fin.is_finished());
        prop_assert!(!fin.is_due(u64::MAX));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);

        // Terminal entry refuses further record() and withdraw().
        prop_assert!(outbox.record(&id, cur_now, Outcome::Delivered).is_err());
        prop_assert!(outbox.withdraw(&id).is_err());

        // Reopen preserves terminal state.
        let reopened = Outbox::open(&path).unwrap();
        let re_fin = reopened.entry(&id).unwrap();
        prop_assert_eq!(re_fin.finish, Some(Finish::GaveUp));
        prop_assert_eq!(re_fin.attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn withdraw_unattempted_persists_and_allows_reenqueue(
        target_seed in arb_id32(),
        id in arb_ident(),
    ) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).unwrap();
        let env = make_envelope(&id, "alice", "bob", "w1", 42);
        outbox.enqueue(&target, env.clone()).unwrap();
        outbox.withdraw(&id).unwrap();
        prop_assert!(outbox.entry(&id).is_none());
        prop_assert!(outbox.is_empty());

        let mut reopened = Outbox::open(&path).unwrap();
        prop_assert!(reopened.entry(&id).is_none());
        reopened.enqueue(&target, env).unwrap();
        prop_assert_eq!(reopened.len(), 1);
    }

    #[test]
    fn enqueue_many_is_atomic_on_duplicate_or_bad_target(
        target_seed in arb_id32(),
        id_a in arb_ident(),
        id_b in arb_ident(),
    ) {
        prop_assume!(id_a != id_b);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).unwrap();

        // Duplicate key inside batch -> zero entries written.
        let dup_batch = vec![
            (target.clone(), Payload::Envelope(make_envelope(&id_a, "a", "b", "w", 1))),
            (target.clone(), Payload::Envelope(make_envelope(&id_a, "a", "b", "w", 2))),
        ];
        prop_assert!(outbox.enqueue_many(dup_batch).is_err());
        prop_assert!(outbox.is_empty());

        // Malformed target in second item -> zero entries written.
        let bad_target_batch = vec![
            (target.clone(), Payload::Envelope(make_envelope(&id_a, "a", "b", "w", 1))),
            ("not-a-valid-iroh-target".to_owned(), Payload::Envelope(make_envelope(&id_b, "a", "b", "w", 2))),
        ];
        prop_assert!(outbox.enqueue_many(bad_target_batch).is_err());
        prop_assert!(outbox.is_empty());

        // Valid batch commits all items atomically.
        let good_batch = vec![
            (target.clone(), Payload::Envelope(make_envelope(&id_a, "a", "b", "w", 1))),
            (target, Payload::Envelope(make_envelope(&id_b, "a", "b", "w", 2))),
        ];
        let keys = outbox.enqueue_many(good_batch).unwrap();
        prop_assert_eq!(keys.len(), 2);
        prop_assert_eq!(outbox.len(), 2);
    }

    #[test]
    fn due_checked_disjointly_partitions_due_entries_and_rejects_bad_targets(
        target_seed in arb_id32(),
        ids in prop::collection::btree_set(arb_ident(), 1..=6),
        bad_target in "[!@#$%^&*() ]{1,16}",
        now in 0u64..=10_000u64,
    ) {
        prop_assert!(check_target(&bad_target).is_err());

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).unwrap();
        for id in &ids {
            outbox.enqueue(&target, make_envelope(id, "a", "b", "w", now)).unwrap();
        }

        let (admitted, denied) = outbox.due_checked(now, |entry| {
            entry.payload.key(&entry.target).len() % 2 == 0
        });
        let adm_set: BTreeSet<String> = admitted.iter().cloned().collect();
        let den_set: BTreeSet<String> = denied.iter().cloned().collect();
        let due_set: BTreeSet<String> = outbox.due(now).into_iter().collect();

        prop_assert!(adm_set.is_disjoint(&den_set));
        prop_assert_eq!(adm_set.len() + den_set.len(), outbox.due_count(now));
        let union: BTreeSet<String> = adm_set.union(&den_set).cloned().collect();
        prop_assert_eq!(union, due_set);
    }
}
