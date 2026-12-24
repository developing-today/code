//! Cross-module property-based tests for `pio` (Private Interest Overlap + RBSR
//! set reconciliation) and `envelope_outbox` (durable journal replay, retry/backoff
//! state machine, withdrawal, bounded finished-entry retention, and crash-tail
//! recovery).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, check_target};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;
use tempfile::TempDir;

fn valid_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

fn make_envelope(id: &str, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from: "alice".to_owned(),
        to: "bob".to_owned(),
        audience: "world-1".to_owned(),
        id: id.to_owned(),
        request: None,
        at,
        signature: "00".to_owned(),
    }
}

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,16}", "[a-z0-9_-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn pio_bind_hash_domain_separation_and_no_concatenation_collision(
        prefix in "[a-z]{1,8}",
        middle in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 0..64),
        cap_b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_a_again = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, cap_hash_a_again);

        // Moving `middle` from namespace to topic produces distinct length-prefixed hashes.
        let left = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        prop_assert_ne!(bind_hash(&left, &cap_hash_a), bind_hash(&right, &cap_hash_a));

        // Different capabilities for the same interest yield distinct bind hashes.
        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(bind_hash(&left, &cap_hash_a), bind_hash(&left, &cap_hash_b));
        }
    }

    #[test]
    fn pio_overlap_symmetry_epoch_isolation_and_dedup(
        local_pairs in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 1..16)), 0..12),
        remote_pairs in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 1..16)), 0..12),
        epoch in 0u64..1_000u64,
        other_epoch in 1_001u64..2_000u64,
    ) {
        let local_hashed: Vec<(Interest, [u8; 32])> = local_pairs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let remote_hashed: Vec<(Interest, [u8; 32])> = remote_pairs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();

        let local_ann: Vec<PioAnnouncement> = local_hashed
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let remote_ann: Vec<PioAnnouncement> = remote_hashed
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&local_hashed, &remote_ann, epoch);
        let ba = overlap(&remote_hashed, &local_ann, epoch);
        prop_assert_eq!(&ab, &ba);

        // Output is strictly sorted and deduplicated.
        for window in ab.windows(2) {
            prop_assert!(window[0] < window[1]);
        }

        // Announcements from a different epoch never produce an overlap.
        let wrong_epoch_ann: Vec<PioAnnouncement> = remote_hashed
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, other_epoch))
            .collect();
        prop_assert!(overlap(&local_hashed, &wrong_epoch_ann, epoch).is_empty());
    }

    #[test]
    fn pio_reconcile_exact_symmetric_difference_symmetry_and_convergence(
        local_entries in prop::collection::btree_set(any::<[u8; 32]>(), 0..40),
        remote_entries in prop::collection::btree_set(any::<[u8; 32]>(), 0..40),
        leaf_size in 1u64..=16u64,
    ) {
        let forward = reconcile(&local_entries, &remote_entries, leaf_size);
        let reverse = reconcile(&remote_entries, &local_entries, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> =
            local_entries.difference(&remote_entries).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> =
            remote_entries.difference(&local_entries).copied().collect();

        prop_assert_eq!(&forward.only_local, &expected_only_local);
        prop_assert_eq!(&forward.only_remote, &expected_only_remote);
        prop_assert_eq!(&reverse.only_local, &expected_only_remote);
        prop_assert_eq!(&reverse.only_remote, &expected_only_local);
        prop_assert!(forward.rounds >= 1);

        // Applying the diff converges local to remote identically.
        let mut converged = local_entries.clone();
        for missing in &forward.only_remote {
            converged.insert(*missing);
        }
        for extra in &forward.only_local {
            converged.remove(extra);
        }
        prop_assert_eq!(converged, remote_entries);

        // Reconciling identical sets always terminates in exactly 1 round with empty diffs.
        let same = reconcile(&local_entries, &local_entries, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    #[test]
    fn outbox_retry_backoff_persistence_and_crash_tail_recovery(
        target_seed in any::<[u8; 32]>(),
        start_now in 1_000_000u64..10_000_000_000u64,
        retry_count in 1u32..MAX_ATTEMPTS,
        finish_delivered in any::<bool>(),
    ) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);
        prop_assert!(check_target(&target).is_ok());

        let mut outbox = Outbox::open(&path).expect("open empty outbox");
        outbox.enqueue(&target, make_envelope("env-1", start_now)).expect("enqueue");
        // Duplicate enqueue is refused.
        prop_assert!(outbox.enqueue(&target, make_envelope("env-1", start_now)).is_err());
        // Freshly queued entry is immediately due.
        prop_assert_eq!(outbox.due(start_now), vec!["env-1".to_owned()]);

        let mut now = start_now;
        for attempt in 1..=retry_count {
            outbox
                .record("env-1", now, Outcome::Retry(format!("transient-{attempt}")))
                .expect("record retry");
            let next_at = outbox.entry("env-1").expect("entry exists").next_at;
            let entry = outbox.entry("env-1").expect("entry exists");
            prop_assert_eq!(entry.attempts, attempt);
            prop_assert_eq!(entry.finish, None);
            prop_assert!(entry.next_at > now);
            // Not due before next_at, due at next_at.
            prop_assert!(outbox.due(next_at - 1).is_empty());
            prop_assert_eq!(outbox.due(next_at), vec!["env-1".to_owned()]);
            // Once attempted, withdrawal must fail.
            prop_assert!(outbox.withdraw("env-1").is_err());
            now = next_at;
        }

        // Simulate a crash-truncated trailing line without newline; replay must ignore it.
        {
            let mut file = OpenOptions::new().append(true).open(&path).expect("open append");
            file.write_all(b"{\"op\":\"attempted\",\"id\":\"env-1\",\"partial").expect("write partial");
        }
        let mut reopened = Outbox::open(&path).expect("reopen after partial line");
        let entry = reopened.entry("env-1").expect("entry survived replay");
        prop_assert_eq!(entry.attempts, retry_count);
        prop_assert_eq!(entry.finish, None);

        // Finalize as Delivered or Refused; further records must be rejected.
        let outcome = if finish_delivered {
            Outcome::Delivered
        } else {
            Outcome::Refused("permanent".to_owned())
        };
        reopened.record("env-1", now, outcome).expect("record finish");
        let expected_finish = if finish_delivered {
            Finish::Delivered
        } else {
            Finish::Refused
        };
        let done = reopened.entry("env-1").expect("finished entry");
        prop_assert_eq!(done.finish, Some(expected_finish));
        prop_assert!(reopened.due(u64::MAX).is_empty());
        prop_assert!(reopened.record("env-1", now, Outcome::Delivered).is_err());
    }

    #[test]
    fn outbox_gives_up_at_max_attempts_and_withdraws_unattempted(
        target_seed in any::<[u8; 32]>(),
        now in 1_000u64..1_000_000u64,
    ) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);

        let mut outbox = Outbox::open(&path).expect("open");
        outbox.enqueue(&target, make_envelope("withdraw-me", now)).expect("enqueue withdraw");
        outbox.withdraw("withdraw-me").expect("withdraw unattempted");
        prop_assert!(outbox.entry("withdraw-me").is_none());

        outbox.enqueue(&target, make_envelope("give-up", now)).expect("enqueue give-up");
        let mut t = now;
        for _ in 0..MAX_ATTEMPTS {
            outbox
                .record("give-up", t, Outcome::Retry("offline".to_owned()))
                .expect("record retry");
            t = t.saturating_add(60_000);
        }
        let entry = outbox.entry("give-up").expect("entry exists");
        prop_assert_eq!(entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
    }

    #[test]
    fn outbox_retains_at_most_max_finished_entries_across_reopen(
        target_seed in any::<[u8; 32]>(),
        extra_finished in 1usize..12usize,
    ) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);
        let total = MAX_FINISHED_ENTRIES + extra_finished;

        let mut outbox = Outbox::open(&path).expect("open");
        for i in 0..total {
            let idx = u64::try_from(i).expect("index fits u64");
            let id = format!("fin-{i:04}");
            outbox.enqueue(&target, make_envelope(&id, 1_000 + idx)).expect("enqueue");
            outbox.record(&id, 2_000 + idx, Outcome::Delivered).expect("deliver");
        }
        prop_assert_eq!(outbox.entries().count(), MAX_FINISHED_ENTRIES);

        let reopened = Outbox::open(&path).expect("reopen compacted");
        prop_assert_eq!(reopened.entries().count(), MAX_FINISHED_ENTRIES);
        // Oldest finished entries were evicted; newest survive.
        prop_assert!(reopened.entry("fin-0000").is_none());
        let newest = format!("fin-{:04}", total - 1);
        prop_assert!(reopened.entry(&newest).is_some());
    }
}
