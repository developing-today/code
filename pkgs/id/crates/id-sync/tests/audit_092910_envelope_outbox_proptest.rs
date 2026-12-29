//! Property-based tests for `id_sync::envelope_outbox` durable journal,
//! state machine, backoff saturation, and target validation
//! (Run 77 audit, seed `de3e5234e7e2bda1`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Entry, Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use proptest::prelude::*;

fn sample_envelope(id: String, from: String, to: String, at: u64) -> Envelope {
    Envelope {
        kind: EnvelopeKind::FriendRequest,
        from,
        to,
        audience: "club".to_owned(),
        id,
        request: None,
        at,
        signature: "00".to_owned(),
    }
}

fn valid_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

fn arb_finish() -> impl Strategy<Value = Finish> {
    prop_oneof![
        Just(Finish::Delivered),
        Just(Finish::Refused),
        Just(Finish::GaveUp),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_finish_serde_snake_case_roundtrip(finish in arb_finish()) {
        let json = serde_json::to_string(&finish).unwrap();
        let expected = match finish {
            Finish::Delivered => "\"delivered\"",
            Finish::Refused => "\"refused\"",
            Finish::GaveUp => "\"gave_up\"",
        };
        prop_assert_eq!(json.as_str(), expected);
        let decoded: Finish = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, finish);
        prop_assert_eq!(MAX_ATTEMPTS, 12);
        prop_assert_eq!(MAX_FINISHED_ENTRIES, 100);
    }

    #[test]
    fn prop_entry_is_finished_and_is_due_invariants(
        id in "[a-z0-9_-]{1,16}",
        next_at in any::<u64>(),
        now in any::<u64>(),
        finish in prop::option::of(arb_finish()),
        attempts in 0_u32..=MAX_ATTEMPTS,
    ) {
        let env = sample_envelope(id.clone(), "ann".to_owned(), "bo".to_owned(), 1_000);
        let payload = Payload::Envelope(env);
        prop_assert_eq!(payload.key("any-target"), id);

        let entry = Entry {
            target: "target".to_owned(),
            payload,
            attempts,
            next_at,
            last_error: None,
            finish,
        };
        prop_assert_eq!(entry.is_finished(), finish.is_some());
        prop_assert_eq!(entry.is_due(now), finish.is_none() && next_at <= now);
    }

    #[test]
    fn prop_check_target_accepts_valid_node_ids_and_rejects_garbage(
        seed in any::<[u8; 32]>(),
        garbage in "[^a-zA-Z0-9]{1,24}",
    ) {
        let target = valid_target(seed);
        prop_assert!(check_target(&target).is_ok());
        prop_assert!(check_target(&garbage).is_err());
    }

    #[test]
    fn prop_outbox_enqueue_withdraw_and_reopen_roundtrip(
        seed in any::<[u8; 32]>(),
        count in 1_usize..=6,
        withdraw_idx in 0_usize..6,
        now in 1_000_u64..10_000_000,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(seed);

        let mut outbox = Outbox::open(&path).unwrap();
        prop_assert!(outbox.is_empty());

        let ids: Vec<String> = (0..count).map(|i| format!("env-{i}")).collect();
        for id in &ids {
            outbox
                .enqueue(&target, sample_envelope(id.clone(), "ann".to_owned(), "bo".to_owned(), now))
                .unwrap();
        }
        prop_assert_eq!(outbox.len(), count);
        prop_assert_eq!(outbox.pending_count(), count);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), count);

        // Duplicate enqueue is rejected.
        prop_assert!(
            outbox
                .enqueue(&target, sample_envelope(ids[0].clone(), "ann".to_owned(), "bo".to_owned(), now))
                .is_err()
        );

        let to_withdraw = &ids[withdraw_idx % count];
        outbox.withdraw(to_withdraw).unwrap();
        prop_assert_eq!(outbox.len(), count - 1);
        prop_assert!(outbox.entry(to_withdraw).is_none());

        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.len(), count - 1);
        prop_assert_eq!(reopened.pending_count(), count - 1);
        prop_assert!(reopened.entry(to_withdraw).is_none());
    }

    #[test]
    fn prop_outbox_retry_backoff_saturation_and_gave_up(
        seed in any::<[u8; 32]>(),
        start_now in prop_oneof![0_u64..1_000_000_000, (u64::MAX - 120_000)..=u64::MAX],
        err_msg in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("retry-outbox.jsonl");
        let target = valid_target(seed);

        let mut outbox = Outbox::open(&path).unwrap();
        outbox
            .enqueue(&target, sample_envelope("env-retry".to_owned(), "ann".to_owned(), "bo".to_owned(), 1))
            .unwrap();

        let mut prev_next = 0_u64;
        for step in 1..MAX_ATTEMPTS {
            outbox
                .record("env-retry", start_now, Outcome::Retry(err_msg.clone()))
                .unwrap();
            let entry = outbox.entry("env-retry").unwrap();
            prop_assert_eq!(entry.attempts, step);
            prop_assert!(!entry.is_finished());
            prop_assert!(entry.next_at >= start_now);
            prop_assert!(entry.next_at >= prev_next);
            prev_next = entry.next_at;
        }

        // Final retry reaches MAX_ATTEMPTS and transitions to GaveUp.
        outbox
            .record("env-retry", start_now, Outcome::Retry(err_msg))
            .unwrap();
        let finished = outbox.entry("env-retry").unwrap();
        prop_assert_eq!(finished.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(finished.finish, Some(Finish::GaveUp));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 1);
        prop_assert!(outbox.record("env-retry", start_now, Outcome::Delivered).is_err());

        let reopened = Outbox::open(&path).unwrap();
        let persisted = reopened.entry("env-retry").unwrap();
        prop_assert_eq!(persisted.finish, Some(Finish::GaveUp));
        prop_assert_eq!(persisted.attempts, MAX_ATTEMPTS);
    }
}
