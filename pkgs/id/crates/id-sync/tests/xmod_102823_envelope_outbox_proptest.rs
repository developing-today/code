//! Property-based tests for `id_sync::envelope_outbox`
//! (Refs #1620, #5529, #5635).
//!
//! Exercises `Outbox` durable journal replay, duplicate rejection,
//! pre-attempt withdrawal, retry backoff and `MAX_ATTEMPTS` exhaustion
//! (`Finish::GaveUp`), terminal `Delivered`/`Refused` states, torn-tail
//! crash recovery, `due_checked` partitioning, and `check_target` validation.

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target};
use proptest::prelude::*;

fn make_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

fn make_envelope(id: &str, from: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: from.to_owned(),
        to: "bob".to_owned(),
        audience: "club".to_owned(),
        id: id.to_owned(),
        request: None,
        at,
        signature: "00".to_owned(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_enqueue_duplicate_reject_and_reopen_roundtrip(
        target_seed in any::<[u8; 32]>(),
        ids in proptest::collection::btree_set("[a-z0-9]{4,16}", 1..=6),
        now in 0u64..1_000_000_000u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        prop_assert!(outbox.is_empty());

        for id in &ids {
            outbox
                .enqueue(&target, make_envelope(id, "alice", now))
                .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err}")))?;
        }
        prop_assert_eq!(outbox.len(), ids.len());
        prop_assert_eq!(outbox.pending_count(), ids.len());
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), ids.len());

        if let Some(first_id) = ids.iter().next() {
            prop_assert!(outbox.enqueue(&target, make_envelope(first_id, "alice", now)).is_err());
        }

        drop(outbox);
        let reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert_eq!(reopened.len(), ids.len());
        prop_assert_eq!(reopened.pending_count(), ids.len());
        for id in &ids {
            let Some(entry) = reopened.entry(id) else {
                return Err(TestCaseError::fail(format!("missing replayed entry {id}")));
            };
            prop_assert_eq!(&entry.target, &target);
            prop_assert_eq!(entry.attempts, 0);
            prop_assert_eq!(entry.next_at, 0);
            prop_assert_eq!(entry.finish, None);
            prop_assert!(entry.is_due(now));
        }
    }

    #[test]
    fn prop_withdraw_only_allowed_before_first_attempt(
        target_seed in any::<[u8; 32]>(),
        id_a in "a_[a-z0-9]{4,12}",
        id_b in "b_[a-z0-9]{4,12}",
        now in 1_000u64..100_000_000u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id_a, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("enqueue a failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id_b, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("enqueue b failed: {err}")))?;

        outbox
            .withdraw(&id_a)
            .map_err(|err| TestCaseError::fail(format!("withdraw a failed: {err}")))?;
        prop_assert!(outbox.entry(&id_a).is_none());
        prop_assert_eq!(outbox.len(), 1);

        outbox
            .record(&id_b, now, Outcome::Retry("transient".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("record retry failed: {err}")))?;
        prop_assert!(outbox.withdraw(&id_b).is_err());
        prop_assert!(outbox.entry(&id_b).is_some());

        drop(outbox);
        let mut reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert!(reopened.entry(&id_a).is_none());
        prop_assert!(reopened.entry(&id_b).is_some());
        reopened
            .enqueue(&target, make_envelope(&id_a, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("re-enqueue a failed: {err}")))?;
        prop_assert_eq!(reopened.len(), 2);
    }

    #[test]
    fn prop_retry_backoff_and_give_up_at_max_attempts(
        target_seed in any::<[u8; 32]>(),
        id in "retry_[a-z0-9]{4,12}",
        base_now in 1_000u64..1_000_000_000u64,
        err_msg in "[a-z ]{1,24}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id, "alice", base_now))
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err}")))?;

        let mut current_now = base_now;
        for attempt in 1..MAX_ATTEMPTS {
            outbox
                .record(&id, current_now, Outcome::Retry(err_msg.clone()))
                .map_err(|err| TestCaseError::fail(format!("retry {attempt} failed: {err}")))?;
            let Some(entry) = outbox.entry(&id) else {
                return Err(TestCaseError::fail("entry vanished during retries"));
            };
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at > current_now);
            prop_assert!(!entry.is_due(current_now));
            prop_assert!(entry.is_due(entry.next_at));
            current_now = entry.next_at;
        }

        outbox
            .record(&id, current_now, Outcome::Retry(err_msg.clone()))
            .map_err(|err| TestCaseError::fail(format!("final retry failed: {err}")))?;
        let Some(final_entry) = outbox.entry(&id) else {
            return Err(TestCaseError::fail("entry vanished at MAX_ATTEMPTS"));
        };
        prop_assert_eq!(final_entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(final_entry.finish, Some(Finish::GaveUp));
        prop_assert_eq!(final_entry.last_error.as_deref(), Some(err_msg.as_str()));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert!(outbox.record(&id, current_now, Outcome::Delivered).is_err());

        drop(outbox);
        let reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        let Some(replayed) = reopened.entry(&id) else {
            return Err(TestCaseError::fail("replayed gave-up entry missing"));
        };
        prop_assert_eq!(replayed.finish, Some(Finish::GaveUp));
        prop_assert_eq!(replayed.attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn prop_delivered_and_refused_are_terminal_and_persisted(
        target_seed in any::<[u8; 32]>(),
        id_ok in "ok_[a-z0-9]{4,10}",
        id_ref in "ref_[a-z0-9]{4,10}",
        reason in "[a-z0-9_]{1,20}",
        now in 1_000u64..100_000_000u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id_ok, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("enqueue ok failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id_ref, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("enqueue ref failed: {err}")))?;

        outbox
            .record(&id_ok, now, Outcome::Delivered)
            .map_err(|err| TestCaseError::fail(format!("record delivered failed: {err}")))?;
        outbox
            .record(&id_ref, now, Outcome::Refused(reason.clone()))
            .map_err(|err| TestCaseError::fail(format!("record refused failed: {err}")))?;

        prop_assert!(outbox.due(u64::MAX).is_empty());
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 2);
        prop_assert!(outbox.record(&id_ok, now, Outcome::Delivered).is_err());
        prop_assert!(outbox.record(&id_ref, now, Outcome::Delivered).is_err());

        drop(outbox);
        let reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        let Some(ok_entry) = reopened.entry(&id_ok) else {
            return Err(TestCaseError::fail("missing delivered entry"));
        };
        let Some(ref_entry) = reopened.entry(&id_ref) else {
            return Err(TestCaseError::fail("missing refused entry"));
        };
        prop_assert_eq!(ok_entry.finish, Some(Finish::Delivered));
        prop_assert_eq!(&ok_entry.last_error, &None);
        prop_assert_eq!(ref_entry.finish, Some(Finish::Refused));
        prop_assert_eq!(ref_entry.last_error.as_deref(), Some(reason.as_str()));
    }

    #[test]
    fn prop_torn_tail_dropped_on_reopen_preserving_committed_entries(
        target_seed in any::<[u8; 32]>(),
        id in "torn_[a-z0-9]{4,12}",
        torn_suffix in "[a-zA-Z0-9{:, ]{1,48}",
        now in 1_000u64..100_000_000u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        outbox
            .enqueue(&target, make_envelope(&id, "alice", now))
            .map_err(|err| TestCaseError::fail(format!("enqueue failed: {err}")))?;
        drop(outbox);

        let mut file = OpenOptions::new()
            .append(true)
            .open(&journal)
            .map_err(|err| TestCaseError::fail(format!("append open failed: {err}")))?;
        file.write_all(torn_suffix.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("torn write failed: {err}")))?;
        drop(file);

        let reopened = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("reopen after torn tail failed: {err}")))?;
        prop_assert_eq!(reopened.len(), 1);
        prop_assert!(reopened.entry(&id).is_some());
    }

    #[test]
    fn prop_due_checked_partition_and_invalid_target_rejection(
        target_seed in any::<[u8; 32]>(),
        ids in proptest::collection::btree_set("[a-z0-9]{4,12}", 1..=6),
        bad_target in "invalid-target-[a-z0-9]{1,16}",
        now in 1_000u64..100_000_000u64,
    ) {
        prop_assert!(check_target(&bad_target).is_err());

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = make_target(target_seed);

        let mut outbox = Outbox::open(&journal)
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        prop_assert!(outbox.enqueue(&bad_target, make_envelope("bad", "alice", now)).is_err());
        prop_assert!(outbox.is_empty());

        let batch: Vec<(String, Payload)> = ids
            .iter()
            .enumerate()
            .map(|(idx, id)| {
                let from = if idx % 2 == 0 { "allow_user" } else { "deny_user" };
                (target.clone(), Payload::Envelope(make_envelope(id, from, now)))
            })
            .collect();
        let keys = outbox
            .enqueue_many(batch)
            .map_err(|err| TestCaseError::fail(format!("enqueue_many failed: {err}")))?;
        prop_assert_eq!(keys.len(), ids.len());

        let (admitted, denied) = outbox.due_checked(now, |entry| match &entry.payload {
            Payload::Envelope(env) => env.from == "allow_user",
            Payload::Artifact(_) => true,
        });
        let admitted_set: BTreeSet<String> = admitted.into_iter().collect();
        let denied_set: BTreeSet<String> = denied.into_iter().collect();
        prop_assert!(admitted_set.is_disjoint(&denied_set));
        prop_assert_eq!(admitted_set.len() + denied_set.len(), outbox.due(now).len());
        prop_assert_eq!(outbox.pending_count(), ids.len());
    }
}
