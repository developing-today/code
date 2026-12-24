//! Cross-module property-based tests for `envelope_net` and `envelope_outbox`
//! (Run 46, `20261224-041702`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload, check_target};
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

proptest! {
    #[test]
    fn envelope_net_reply_json_roundtrip_and_alpn_pin(
        variant in 0_u8..4,
        msg in "[a-zA-Z0-9 _.:-]{0,48}",
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };

        let json = serde_json::to_string(&reply).unwrap();
        let decoded: Reply = serde_json::from_str(&json).unwrap();

        match (variant, decoded) {
            (0, Reply::Applied) => prop_assert!(json.contains("\"applied\"")),
            (1, Reply::Duplicate) => prop_assert!(json.contains("\"duplicate\"")),
            (2, Reply::Refused { message }) => {
                prop_assert!(json.contains("\"refused\""));
                prop_assert_eq!(message, msg);
            }
            (_, Reply::Retry { message }) => {
                prop_assert!(json.contains("\"retry\""));
                prop_assert_eq!(message, msg);
            }
            _ => prop_assert!(false, "unexpected decoded Reply variant"),
        }
    }

    #[test]
    fn outbox_durable_enqueue_retry_deliver_and_reopen_roundtrip(
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..1_900_000_000,
        err_msg in "[a-z0-9 ]{1,32}",
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");

        let sender_key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let to_hex = hex_lower(&SigningKey::from_bytes(&target_seed).verifying_key().to_bytes());
        let env = Envelope::signed(
            &sender_key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            "world-r46",
            None,
            now,
        )
        .unwrap();
        let expected_key = Payload::Envelope(env.clone()).key(&to_hex);
        prop_assert_eq!(&expected_key, &env.id);

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&to_hex, env).unwrap();

        // Newly queued entry is immediately due.
        let due = outbox.due(now);
        prop_assert_eq!(due, vec![expected_key.clone()]);

        // Recording a Retry increments attempts, schedules future backoff, and keeps finish None.
        outbox
            .record(&expected_key, now, Outcome::Retry(err_msg.clone()))
            .unwrap();
        let entry = outbox.entry(&expected_key).unwrap();
        prop_assert_eq!(entry.attempts, 1);
        prop_assert!(entry.next_at > now);
        prop_assert_eq!(entry.finish, None);
        prop_assert_eq!(entry.last_error.as_deref(), Some(err_msg.as_str()));

        // Recording Delivered marks Finish::Delivered and clears due list.
        let next_at = entry.next_at;
        outbox
            .record(&expected_key, next_at, Outcome::Delivered)
            .unwrap();
        prop_assert!(outbox.due(next_at + 10_000).is_empty());

        // Re-opening from disk preserves finished state.
        let reopened = Outbox::open(&path).unwrap();
        let persisted = reopened.entry(&expected_key).unwrap();
        prop_assert_eq!(persisted.finish, Some(Finish::Delivered));
        prop_assert_eq!(persisted.attempts, 2);
    }

    #[test]
    fn outbox_max_attempts_transitions_to_gave_up_and_withdraw_removes_queued(
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..1_900_000_000,
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox_max.jsonl");

        let sender_key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let to_hex = hex_lower(&SigningKey::from_bytes(&target_seed).verifying_key().to_bytes());

        let env1 = Envelope::signed(
            &sender_key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            "world-r46",
            None,
            now,
        )
        .unwrap();
        let id1 = env1.id.clone();

        let env2 = Envelope::signed(
            &sender_key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            "world-r46",
            None,
            now + 1,
        )
        .unwrap();
        let id2 = env2.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&to_hex, env1).unwrap();
        outbox.enqueue(&to_hex, env2).unwrap();

        // Withdraw removes id2 cleanly.
        outbox.withdraw(&id2).unwrap();
        prop_assert!(outbox.entry(&id2).is_none());

        // MAX_ATTEMPTS retries transition id1 to Finish::GaveUp.
        let mut t = now;
        for _ in 0..MAX_ATTEMPTS {
            outbox
                .record(&id1, t, Outcome::Retry("transient".to_owned()))
                .unwrap();
            t = outbox.entry(&id1).unwrap().next_at;
        }
        let final_entry = outbox.entry(&id1).unwrap();
        prop_assert_eq!(final_entry.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(final_entry.finish, Some(Finish::GaveUp));
        prop_assert!(outbox.due(t.saturating_add(1_000_000)).is_empty());
    }

    #[test]
    fn outbox_check_target_rejects_malformed_strings(
        bad in "[g-zG-Z!@#$%^&*() ]{0,24}",
    ) {
        prop_assert!(check_target(&bad).is_err());
    }
}
