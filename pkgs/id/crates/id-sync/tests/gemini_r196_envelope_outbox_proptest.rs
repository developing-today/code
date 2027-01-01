//! Property-based tests for `id_sync::envelope_outbox` pure invariants and
//! durable journal state-machine transitions (Run 196, Refs #21561).

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write as _;

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Entry, Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use iroh::{EndpointAddr, SecretKey};
use proptest::prelude::*;

fn make_envelope(id: &str, kind: EnvelopeKind, at: u64) -> Envelope {
    Envelope {
        kind,
        from: "sender-account".to_owned(),
        to: "recipient-account".to_owned(),
        audience: "world-alpha".to_owned(),
        id: id.to_owned(),
        request: match kind {
            EnvelopeKind::FriendRequest => None,
            EnvelopeKind::FriendAccept => Some(format!("req-{id}")),
        },
        at,
        signature: "00".to_owned(),
    }
}

fn finish_strategy() -> impl Strategy<Value = Finish> {
    prop_oneof![
        Just(Finish::Delivered),
        Just(Finish::Refused),
        Just(Finish::GaveUp),
    ]
}

fn kind_strategy() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

#[test]
fn outbox_constants_match_documented_bounds() {
    assert_eq!(MAX_ATTEMPTS, 12);
    assert_eq!(MAX_FINISHED_ENTRIES, 100);
}

proptest! {
    #[test]
    fn check_target_accepts_any_node_id_and_rejects_malformed_inputs(
        seed in any::<[u8; 32]>(),
        bad in prop_oneof![
            Just(String::new()),
            Just("   ".to_owned()),
            Just("not-a-node-id".to_owned()),
            Just("https://example.invalid/envelope".to_owned()),
            "[g-zG-Z]{4,24}",
        ],
    ) {
        let id = SecretKey::from_bytes(&seed).public();
        let target = id.to_string();
        let parsed = check_target(&target)
            .map_err(|e| TestCaseError::fail(format!("valid EndpointId rejected: {e:#}")))?;
        prop_assert_eq!(parsed, EndpointAddr::from(id));
        prop_assert!(check_target(&bad).is_err());
    }

    #[test]
    fn finish_serde_roundtrip_and_snake_case_tags(finish in finish_strategy()) {
        let encoded = serde_json::to_string(&finish)
            .map_err(|e| TestCaseError::fail(format!("serialize Finish failed: {e}")))?;
        let expected = match finish {
            Finish::Delivered => "\"delivered\"",
            Finish::Refused => "\"refused\"",
            Finish::GaveUp => "\"gave_up\"",
        };
        prop_assert_eq!(encoded.as_str(), expected);
        let decoded: Finish = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize Finish failed: {e}")))?;
        prop_assert_eq!(decoded, finish);
    }

    #[test]
    fn payload_key_and_entry_predicates_are_consistent(
        id in "[a-z0-9_-]{1,24}",
        target in "[a-z0-9]{8,24}",
        kind in kind_strategy(),
        at in any::<u64>(),
        next_at in any::<u64>(),
        now in any::<u64>(),
        finish in prop::option::of(finish_strategy()),
    ) {
        let env = make_envelope(&id, kind, at);
        let payload = Payload::Envelope(env);
        prop_assert_eq!(payload.key(&target), id);

        let entry = Entry {
            target,
            payload,
            attempts: 0,
            next_at,
            last_error: None,
            finish,
        };
        prop_assert_eq!(entry.is_finished(), finish.is_some());
        prop_assert_eq!(entry.is_due(now), finish.is_none() && next_at <= now);
    }

    #[test]
    fn outbox_enqueue_duplicate_withdraw_and_reopen_invariants(
        seed in any::<[u8; 32]>(),
        ids in prop::collection::btree_set("[a-z0-9]{3,12}", 1..8),
        withdraw_idx in any::<usize>(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = SecretKey::from_bytes(&seed).public().to_string();
        let id_list: Vec<String> = ids.into_iter().collect();

        let mut outbox = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("Outbox::open failed: {e:#}")))?;
        prop_assert!(outbox.is_empty());

        for (i, id) in id_list.iter().enumerate() {
            let env = make_envelope(id, EnvelopeKind::FriendRequest, 1_000 + i as u64);
            outbox
                .enqueue(&target, env)
                .map_err(|e| TestCaseError::fail(format!("enqueue failed: {e:#}")))?;
            // Duplicate enqueue of the same envelope ID must be rejected.
            let dup = make_envelope(id, EnvelopeKind::FriendRequest, 2_000 + i as u64);
            prop_assert!(outbox.enqueue(&target, dup).is_err());
        }

        prop_assert_eq!(outbox.len(), id_list.len());
        prop_assert_eq!(outbox.pending_count(), id_list.len());
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(0), id_list.len());

        let chosen = &id_list[withdraw_idx % id_list.len()];
        outbox
            .withdraw(chosen)
            .map_err(|e| TestCaseError::fail(format!("withdraw failed: {e:#}")))?;
        prop_assert!(outbox.entry(chosen).is_none());
        prop_assert!(outbox.withdraw(chosen).is_err());
        prop_assert_eq!(outbox.len(), id_list.len() - 1);

        let reopened = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("reopen failed: {e:#}")))?;
        prop_assert_eq!(reopened.len(), id_list.len() - 1);
        prop_assert!(reopened.entry(chosen).is_none());
        for id in &id_list {
            if id != chosen {
                prop_assert!(reopened.entry(id).is_some());
            }
        }
    }

    #[test]
    fn outbox_retry_progression_reaches_gave_up_at_max_attempts(
        seed in any::<[u8; 32]>(),
        id in "[a-z0-9]{4,12}",
        base_now in 0u64..1_000_000_000_000u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = SecretKey::from_bytes(&seed).public().to_string();

        let mut outbox = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("Outbox::open failed: {e:#}")))?;
        outbox
            .enqueue(&target, make_envelope(&id, EnvelopeKind::FriendRequest, base_now))
            .map_err(|e| TestCaseError::fail(format!("enqueue failed: {e:#}")))?;

        let mut now = base_now;
        for step in 1..MAX_ATTEMPTS {
            outbox
                .record(&id, now, Outcome::Retry(format!("err-{step}")))
                .map_err(|e| TestCaseError::fail(format!("retry record {step} failed: {e:#}")))?;
            let entry = outbox
                .entry(&id)
                .ok_or_else(|| TestCaseError::fail("entry missing after retry"))?;
            prop_assert_eq!(entry.attempts, step);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at > now);
            prop_assert!(!entry.is_due(now));
            prop_assert!(entry.is_due(entry.next_at));
            // Copy the Copy field out before the mutable borrow below:
            // production `Outbox::entry(&self) -> Option<&Entry>`
            // (envelope_outbox.rs:363) vs `Outbox::withdraw(&mut self)`
            // (envelope_outbox.rs:374), and `Entry::next_at: u64`
            // (envelope_outbox.rs:87) — holding `entry` across `withdraw`
            // is E0502.
            let next_at = entry.next_at;
            // Once attempted, withdrawal is forbidden.
            prop_assert!(outbox.withdraw(&id).is_err());
            now = next_at;
        }

        // The MAX_ATTEMPTS-th retry transitions to Finish::GaveUp.
        outbox
            .record(&id, now, Outcome::Retry("final-err".to_owned()))
            .map_err(|e| TestCaseError::fail(format!("final retry record failed: {e:#}")))?;
        let finished = outbox
            .entry(&id)
            .ok_or_else(|| TestCaseError::fail("entry missing after give-up"))?;
        prop_assert_eq!(finished.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(finished.finish, Some(Finish::GaveUp));
        prop_assert!(finished.is_finished());
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert!(outbox.record(&id, now, Outcome::Delivered).is_err());

        let reopened = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("reopen failed: {e:#}")))?;
        let replayed = reopened
            .entry(&id)
            .ok_or_else(|| TestCaseError::fail("entry missing after reopen"))?;
        prop_assert_eq!(replayed.finish, Some(Finish::GaveUp));
        prop_assert_eq!(replayed.attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn outbox_due_checked_partitions_due_entries_disjointly(
        seed in any::<[u8; 32]>(),
        ids in prop::collection::btree_set("[a-z0-9]{4,10}", 1..10),
        threshold in 4usize..=10usize,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = SecretKey::from_bytes(&seed).public().to_string();

        let mut outbox = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("Outbox::open failed: {e:#}")))?;
        for id in &ids {
            outbox
                .enqueue(&target, make_envelope(id, EnvelopeKind::FriendAccept, 100))
                .map_err(|e| TestCaseError::fail(format!("enqueue failed: {e:#}")))?;
        }

        let due_all: BTreeSet<String> = outbox.due(1_000).into_iter().collect();
        let (admitted, denied) = outbox.due_checked(1_000, |entry| match &entry.payload {
            Payload::Envelope(env) => env.id.len() <= threshold,
            Payload::Artifact(_) => false,
        });
        let admitted_set: BTreeSet<String> = admitted.into_iter().collect();
        let denied_set: BTreeSet<String> = denied.into_iter().collect();

        prop_assert!(admitted_set.is_disjoint(&denied_set));
        let union: BTreeSet<String> = admitted_set.union(&denied_set).cloned().collect();
        prop_assert_eq!(union, due_all);
        prop_assert_eq!(outbox.due_count(1_000), ids.len());
    }

    #[test]
    fn outbox_open_truncates_torn_trailing_line_and_preserves_committed(
        seed in any::<[u8; 32]>(),
        id in "[a-z0-9]{4,12}",
        torn_tail in "[a-zA-Z0-9{}:\", ]{1,48}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let journal = dir.path().join("outbox.jsonl");
        let target = SecretKey::from_bytes(&seed).public().to_string();

        let mut outbox = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("Outbox::open failed: {e:#}")))?;
        outbox
            .enqueue(&target, make_envelope(&id, EnvelopeKind::FriendRequest, 42))
            .map_err(|e| TestCaseError::fail(format!("enqueue failed: {e:#}")))?;
        drop(outbox);

        let mut file = OpenOptions::new()
            .append(true)
            .open(&journal)
            .map_err(|e| TestCaseError::fail(format!("open journal append failed: {e}")))?;
        file.write_all(torn_tail.as_bytes())
            .map_err(|e| TestCaseError::fail(format!("append torn tail failed: {e}")))?;
        drop(file);

        let reopened = Outbox::open(&journal)
            .map_err(|e| TestCaseError::fail(format!("reopen after torn tail failed: {e:#}")))?;
        prop_assert_eq!(reopened.len(), 1);
        prop_assert!(reopened.entry(&id).is_some());
    }
}
