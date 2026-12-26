//! Audit property-based tests for `envelope_outbox` and `envelope_net`
//! (Run 63, `20261224-193934`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn signed_envelope(
    sender_seed: [u8; 32],
    target_seed: [u8; 32],
    now: u64,
    world: &str,
) -> (String, Envelope) {
    let sender_key = SigningKey::from_bytes(&sender_seed);
    let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
    let to_hex = hex_lower(
        &SigningKey::from_bytes(&target_seed)
            .verifying_key()
            .to_bytes(),
    );
    let env = Envelope::signed(
        &sender_key,
        EnvelopeKind::FriendRequest,
        &from_hex,
        &to_hex,
        world,
        None,
        now,
    )
    .unwrap();
    (to_hex, env)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn outbox_batch_enqueue_atomic_duplicate_rejection_and_due_checked_partition(
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..1_900_000_000,
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let mut outbox = Outbox::open(&path).unwrap();
        prop_assert!(outbox.is_empty());

        let (to_hex, env1) = signed_envelope(sender_seed, target_seed, now, "world-a");
        let (_, env2) = signed_envelope(sender_seed, target_seed, now.saturating_add(1), "world-b");

        // Duplicate key inside a single enqueue_many batch must fail atomically with zero writes.
        let dup_batch = vec![
            (to_hex.clone(), Payload::Envelope(env1.clone())),
            (to_hex.clone(), Payload::Envelope(env1.clone())),
        ];
        prop_assert!(outbox.enqueue_many(dup_batch).is_err());
        prop_assert!(outbox.is_empty());
        prop_assert_eq!(outbox.pending_count(), 0);

        // Distinct batch enqueues both entries atomically.
        let keys = outbox
            .enqueue_many(vec![
                (to_hex.clone(), Payload::Envelope(env1.clone())),
                (to_hex, Payload::Envelope(env2.clone())),
            ])
            .unwrap();
        prop_assert_eq!(keys.len(), 2);
        prop_assert_eq!(outbox.len(), 2);
        prop_assert_eq!(outbox.pending_count(), 2);

        // due_checked partitions due entries cleanly without finishing denied entries.
        let (admitted, denied) = outbox.due_checked(now, |entry| match &entry.payload {
            Payload::Envelope(e) => e.audience == "world-a",
            Payload::Artifact(_) => false,
        });
        prop_assert_eq!(admitted, vec![env1.id.clone()]);
        prop_assert_eq!(denied, vec![env2.id.clone()]);
        prop_assert_eq!(outbox.pending_count(), 2);
        prop_assert_eq!(outbox.finished_count(), 0);

        // Reopen replays the exact pending set.
        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.len(), 2);
        prop_assert_eq!(reopened.pending_count(), 2);
        prop_assert!(reopened.entry(&env1.id).is_some_and(|e| e.is_due(now) && !e.is_finished()));
        prop_assert!(reopened.entry(&env2.id).is_some_and(|e| e.is_due(now) && !e.is_finished()));
    }

    #[test]
    fn outbox_withdraw_and_max_attempts_gave_up_lifecycle(
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..1_900_000_000,
        err_msg in "[a-z0-9 _-]{1,24}",
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lifecycle.jsonl");
        let mut outbox = Outbox::open(&path).unwrap();

        let (to_hex, env_w) = signed_envelope(sender_seed, target_seed, now, "world-withdraw");
        let id_w = env_w.id.clone();
        outbox.enqueue(&to_hex, env_w).unwrap();
        outbox.withdraw(&id_w).unwrap();
        prop_assert!(outbox.entry(&id_w).is_none());
        prop_assert!(outbox.withdraw(&id_w).is_err());

        let (_, env_r) = signed_envelope(sender_seed, target_seed, now.saturating_add(1), "world-retry");
        let id_r = env_r.id.clone();
        outbox.enqueue(&to_hex, env_r).unwrap();

        let mut clock = now;
        for attempt in 1..=MAX_ATTEMPTS {
            outbox
                .record(&id_r, clock, Outcome::Retry(err_msg.clone()))
                .unwrap();
            // Snapshot the entry's state first: withdrawing needs
            // &mut outbox, which the entry borrow cannot span.
            let (attempts, finished, next_at, finish, due_at_max) = {
                let entry = outbox.entry(&id_r).unwrap();
                (
                    entry.attempts,
                    entry.is_finished(),
                    entry.next_at,
                    entry.finish,
                    entry.is_due(u64::MAX),
                )
            };
            prop_assert_eq!(attempts, attempt);
            // Once attempted, withdraw must always fail.
            prop_assert!(outbox.withdraw(&id_r).is_err());
            if attempt < MAX_ATTEMPTS {
                prop_assert!(!finished);
                prop_assert!(next_at > clock);
                clock = next_at;
            } else {
                prop_assert!(finished);
                prop_assert_eq!(finish, Some(Finish::GaveUp));
                prop_assert!(!due_at_max);
            }
        }

        // Recording again on a finished entry must fail.
        prop_assert!(outbox.record(&id_r, clock, Outcome::Delivered).is_err());

        // Reopen preserves GaveUp terminal state and withdrawn absence.
        let reopened = Outbox::open(&path).unwrap();
        prop_assert!(reopened.entry(&id_w).is_none());
        let final_entry = reopened.entry(&id_r).unwrap();
        prop_assert_eq!(final_entry.finish, Some(Finish::GaveUp));
        prop_assert_eq!(final_entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(reopened.finished_count(), 1);
        prop_assert!(reopened.finished_count() <= MAX_FINISHED_ENTRIES);
    }

    #[test]
    fn envelope_net_reply_variants_roundtrip_and_alpn_constant(
        variant in 0_u8..4,
        detail in "[a-zA-Z0-9 _.:/-]{0,40}",
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: detail.clone() },
            _ => Reply::Retry { message: detail.clone() },
        };
        let encoded = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = serde_json::from_slice(&encoded).unwrap();
        match (variant, decoded) {
            (0, Reply::Applied) | (1, Reply::Duplicate) => {}
            (2, Reply::Refused { message }) | (_, Reply::Retry { message }) => {
                prop_assert_eq!(message, detail);
            }
            _ => prop_assert!(false, "reply variant mismatch after JSON round-trip"),
        }
    }
}
