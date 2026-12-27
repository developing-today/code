//! Property-based tests for `id_sync::envelope_outbox` (Refs #5529).
//!
//! Covers durable enqueue/reopen replay, duplicate rejection, withdrawal rules,
//! retry backoff and `MAX_ATTEMPTS` give-up, terminal `Delivered`/`Refused`
//! outcomes, `due_checked` partitioning, and torn-line crash recovery.

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome};
use proptest::prelude::*;

fn make_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

fn make_envelope(id: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: "ann".to_owned(),
        to: "bo".to_owned(),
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
    fn enqueue_and_reopen_preserves_pending_entries_and_rejects_duplicates(
        target_seed in any::<[u8; 32]>(),
        ids in prop::collection::btree_set("[a-z0-9]{4,12}", 1..8),
        now in 1_000u64..1_000_000_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening empty outbox failed"));
        };
        let target = make_target(target_seed);

        for id in &ids {
            prop_assert!(outbox.enqueue(&target, make_envelope(id, now)).is_ok());
            prop_assert!(outbox.enqueue(&target, make_envelope(id, now)).is_err());
        }

        prop_assert_eq!(outbox.len(), ids.len());
        prop_assert_eq!(outbox.pending_count(), ids.len());
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), ids.len());
        let expected_ids: Vec<String> = ids.iter().cloned().collect();
        prop_assert_eq!(outbox.due(now), expected_ids);

        let Ok(reopened) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("reopening outbox failed"));
        };
        prop_assert_eq!(reopened.len(), ids.len());
        for id in &ids {
            prop_assert_eq!(reopened.entry(id), outbox.entry(id));
        }
    }

    #[test]
    fn withdraw_removes_unattempted_entry_and_rejects_after_attempt(
        target_seed in any::<[u8; 32]>(),
        id in "[a-z0-9]{4,12}",
        now in 1_000u64..1_000_000_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening outbox failed"));
        };
        let target = make_target(target_seed);

        prop_assert!(outbox.enqueue(&target, make_envelope(&id, now)).is_ok());
        prop_assert!(outbox.withdraw(&id).is_ok());
        prop_assert!(outbox.is_empty());
        prop_assert!(outbox.entry(&id).is_none());

        let Ok(mut reopened) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("reopening after withdraw failed"));
        };
        prop_assert!(reopened.is_empty());

        prop_assert!(reopened.enqueue(&target, make_envelope(&id, now)).is_ok());
        prop_assert!(
            reopened
                .record(&id, now, Outcome::Retry("transient".to_owned()))
                .is_ok()
        );
        prop_assert!(reopened.withdraw(&id).is_err());
    }

    #[test]
    fn retry_backoff_advances_next_at_and_gives_up_at_max_attempts(
        target_seed in any::<[u8; 32]>(),
        id in "[a-z0-9]{4,12}",
        t0 in 1_000u64..1_000_000_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening outbox failed"));
        };
        let target = make_target(target_seed);
        prop_assert!(outbox.enqueue(&target, make_envelope(&id, t0)).is_ok());

        let mut now = t0;
        for attempt in 1..MAX_ATTEMPTS {
            prop_assert!(
                outbox
                    .record(&id, now, Outcome::Retry("offline".to_owned()))
                    .is_ok()
            );
            let Some(entry) = outbox.entry(&id) else {
                return Err(TestCaseError::fail("entry disappeared during retries"));
            };
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at > now);
            prop_assert!(!entry.is_due(now));
            prop_assert!(entry.is_due(entry.next_at));
            now = entry.next_at;
        }

        prop_assert!(
            outbox
                .record(&id, now, Outcome::Retry("final".to_owned()))
                .is_ok()
        );
        let Some(entry) = outbox.entry(&id) else {
            return Err(TestCaseError::fail("entry missing after final attempt"));
        };
        prop_assert_eq!(entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
        prop_assert!(entry.is_finished());
        prop_assert!(!entry.is_due(u64::MAX));
        prop_assert!(outbox.record(&id, now, Outcome::Delivered).is_err());

        let Ok(reopened) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("reopening gave-up outbox failed"));
        };
        prop_assert_eq!(reopened.entry(&id), outbox.entry(&id));
    }

    #[test]
    fn delivered_and_refused_are_terminal_and_survive_reopen(
        target_seed in any::<[u8; 32]>(),
        id_ok in "[a-z]{4,8}",
        id_ref in "[0-9]{4,8}",
        now in 1_000u64..1_000_000_000,
        reason in "[a-z ]{1,24}",
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening outbox failed"));
        };
        let target = make_target(target_seed);

        prop_assert!(outbox.enqueue(&target, make_envelope(&id_ok, now)).is_ok());
        prop_assert!(outbox.enqueue(&target, make_envelope(&id_ref, now)).is_ok());
        prop_assert!(outbox.record(&id_ok, now, Outcome::Delivered).is_ok());
        prop_assert!(
            outbox
                .record(&id_ref, now, Outcome::Refused(reason.clone()))
                .is_ok()
        );

        let Some(ok_entry) = outbox.entry(&id_ok) else {
            return Err(TestCaseError::fail("delivered entry missing"));
        };
        prop_assert_eq!(ok_entry.finish, Some(Finish::Delivered));
        prop_assert_eq!(ok_entry.last_error.as_deref(), None);

        let Some(ref_entry) = outbox.entry(&id_ref) else {
            return Err(TestCaseError::fail("refused entry missing"));
        };
        prop_assert_eq!(ref_entry.finish, Some(Finish::Refused));
        prop_assert_eq!(ref_entry.last_error.as_deref(), Some(reason.as_str()));

        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 2);
        prop_assert_eq!(outbox.due_count(u64::MAX), 0);
        prop_assert!(outbox.record(&id_ok, now, Outcome::Delivered).is_err());

        let Ok(reopened) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("reopening finished outbox failed"));
        };
        prop_assert_eq!(reopened.entry(&id_ok), outbox.entry(&id_ok));
        prop_assert_eq!(reopened.entry(&id_ref), outbox.entry(&id_ref));
    }

    #[test]
    fn due_checked_partitions_due_entries_without_finishing_denied(
        target_seed in any::<[u8; 32]>(),
        ids in prop::collection::btree_set("[a-z0-9]{4,10}", 2..8),
        now in 1_000u64..1_000_000_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening outbox failed"));
        };
        let target = make_target(target_seed);

        for id in &ids {
            prop_assert!(outbox.enqueue(&target, make_envelope(id, now)).is_ok());
        }

        let (admitted, denied) =
            outbox.due_checked(now, |entry| entry.payload.key(&entry.target).len() % 2 == 0);
        let admitted_set: BTreeSet<String> = admitted.into_iter().collect();
        let denied_set: BTreeSet<String> = denied.into_iter().collect();

        prop_assert!(admitted_set.is_disjoint(&denied_set));
        let union: BTreeSet<String> = admitted_set.union(&denied_set).cloned().collect();
        prop_assert_eq!(union, ids.clone());
        prop_assert_eq!(outbox.pending_count(), ids.len());
    }

    #[test]
    fn torn_trailing_line_is_dropped_on_reopen_without_losing_committed_entries(
        target_seed in any::<[u8; 32]>(),
        id in "[a-z0-9]{4,12}",
        tail in "[a-z0-9{:, ]{1,32}",
        now in 1_000u64..1_000_000_000,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let journal = dir.path().join("outbox.jsonl");
        let Ok(mut outbox) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("opening outbox failed"));
        };
        let target = make_target(target_seed);
        prop_assert!(outbox.enqueue(&target, make_envelope(&id, now)).is_ok());

        let Ok(mut file) = OpenOptions::new().append(true).open(&journal) else {
            return Err(TestCaseError::fail("opening journal for torn append failed"));
        };
        prop_assert!(file.write_all(tail.as_bytes()).is_ok());
        drop(file);

        let Ok(reopened) = Outbox::open(&journal) else {
            return Err(TestCaseError::fail("reopening after torn tail failed"));
        };
        prop_assert_eq!(reopened.len(), 1);
        prop_assert_eq!(reopened.entry(&id), outbox.entry(&id));
    }
}
