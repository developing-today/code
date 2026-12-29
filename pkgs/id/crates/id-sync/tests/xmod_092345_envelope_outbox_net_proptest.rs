#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `envelope`,
//! `envelope_outbox`, and `envelope_net` (Run 20261224-092345).
//!
//! Refs #4406, #20785.

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn valid_target(seed: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&seed).public().to_string()
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Envelope::signed` enforces sender-key binding at sign time, verifies
    /// cleanly, round-trips through JSON, and rejects tampering on any signed
    /// body field or signature.
    #[test]
    fn prop_envelope_sign_verify_json_roundtrip_and_tamper_rejection(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[a-f0-9]{8,24}",
        audience in "[a-z0-9_-]{3,16}",
        request in prop::option::of("[a-f0-9]{8,16}"),
        at in any::<u64>(),
    ) {
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let other_hex = hex_lower(&other_key.verifying_key().to_bytes());

        if from_hex != other_hex {
            prop_assert!(
                Envelope::signed(
                    &sender_key,
                    kind,
                    &other_hex,
                    &to,
                    &audience,
                    request.as_deref(),
                    at,
                )
                .is_err()
            );
        }

        let env = Envelope::signed(
            &sender_key,
            kind,
            &from_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        let encoded = serde_json::to_vec(&env).unwrap();
        let decoded: Envelope = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered_to = env.clone();
        tampered_to.to.push('x');
        prop_assert!(tampered_to.verify().is_err());

        let mut tampered_aud = env.clone();
        tampered_aud.audience.push('z');
        prop_assert!(tampered_aud.verify().is_err());

        let mut tampered_at = env.clone();
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());

        let mut tampered_kind = env;
        tampered_kind.kind = match tampered_kind.kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(tampered_kind.verify().is_err());
    }

    /// `Outbox` persists enqueued signed envelopes across reopen, tolerates a
    /// torn crash tail line, allows `withdraw` only before first attempt, and
    /// transitions through `Retry` backoff to `Finish::GaveUp` at `MAX_ATTEMPTS`.
    #[test]
    fn prop_outbox_durable_withdraw_retry_gave_up_and_torn_tail_recovery(
        sender_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        base_now in 1_000_000_u64..10_000_000_u64,
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");
        let target = valid_target(target_seed);
        prop_assert!(check_target(&target).is_ok());

        let key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&key.verifying_key().to_bytes());
        let env_withdraw = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "recipient-a",
            "world-1",
            None,
            base_now,
        )
        .unwrap();
        let env_retry = Envelope::signed(
            &key,
            EnvelopeKind::FriendAccept,
            &from_hex,
            "recipient-b",
            "world-1",
            Some(&env_withdraw.id),
            base_now,
        )
        .unwrap();

        let withdraw_id = env_withdraw.id.clone();
        let retry_id = env_retry.id.clone();
        prop_assert_eq!(
            Payload::Envelope(env_retry.clone()).key(&target),
            retry_id.clone()
        );

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, env_withdraw.clone()).unwrap();
        prop_assert!(outbox.enqueue(&target, env_withdraw).is_err());
        outbox.withdraw(&withdraw_id).unwrap();
        prop_assert!(outbox.entry(&withdraw_id).is_none());

        outbox.enqueue(&target, env_retry).unwrap();
        let mut now = base_now;
        for step in 1..MAX_ATTEMPTS {
            outbox
                .record(&retry_id, now, Outcome::Retry(format!("err-{step}")))
                .unwrap();
            let entry = outbox.entry(&retry_id).unwrap();
            prop_assert_eq!(entry.attempts, step);
            prop_assert!(entry.finish.is_none());
            prop_assert!(entry.next_at > now);
            let next_at = entry.next_at;
            prop_assert!(outbox.withdraw(&retry_id).is_err());
            now = next_at;
        }

        // Simulate a crash leaving a torn (unterminated) JSON line at EOF.
        {
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(b"{\"op\":\"attempted\",\"id\":\"torn").unwrap();
        }

        let mut reopened = Outbox::open(&path).unwrap();
        prop_assert!(reopened.entry(&withdraw_id).is_none());
        let entry = reopened.entry(&retry_id).unwrap();
        prop_assert_eq!(entry.attempts, MAX_ATTEMPTS - 1);
        prop_assert!(entry.finish.is_none());

        reopened
            .record(&retry_id, now, Outcome::Retry("final-err".to_owned()))
            .unwrap();
        let done = reopened.entry(&retry_id).unwrap();
        prop_assert_eq!(done.attempts, MAX_ATTEMPTS);
        prop_assert_eq!(done.finish, Some(Finish::GaveUp));
        prop_assert!(reopened.due(u64::MAX).is_empty());
        prop_assert!(reopened.record(&retry_id, now, Outcome::Delivered).is_err());
    }

    /// `Outbox::due_checked` partitions due entries cleanly without mutating
    /// state, `check_target` rejects malformed targets, and `envelope_net::Reply`
    /// variants round-trip through JSON with pinned protocol constants.
    #[test]
    fn prop_outbox_due_checked_and_reply_codec_invariants(
        sender_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        bad_target in "[!@#$%^&*() ]{1,12}",
        msg in "[a-zA-Z0-9 _.:-]{0,48}",
        now in 1_000_u64..100_000_u64,
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
        prop_assert!(MAX_FINISHED_ENTRIES >= 1);
        prop_assert!(check_target(&bad_target).is_err());

        let dir = tempdir().unwrap();
        let path = dir.path().join("due.jsonl");
        let target = valid_target(target_seed);
        let key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&key.verifying_key().to_bytes());

        let env_allow = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "allow-peer",
            "world-a",
            None,
            now,
        )
        .unwrap();
        let env_deny = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "deny-peer",
            "world-b",
            None,
            now,
        )
        .unwrap();
        let allow_id = env_allow.id.clone();
        let deny_id = env_deny.id.clone();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue(&target, env_allow).unwrap();
        outbox.enqueue(&target, env_deny).unwrap();

        let (admitted, denied) = outbox.due_checked(now, |entry| match &entry.payload {
            Payload::Envelope(env) => env.audience == "world-a",
            Payload::Artifact(_) => false,
        });
        prop_assert_eq!(admitted, vec![allow_id]);
        prop_assert_eq!(denied, vec![deny_id.clone()]);
        prop_assert_eq!(outbox.entry(&deny_id).unwrap().attempts, 0);
        prop_assert!(outbox.entry(&deny_id).unwrap().finish.is_none());

        for (reply, expected_status) in [
            (Reply::Applied, "applied"),
            (Reply::Duplicate, "duplicate"),
            (Reply::Refused { message: msg.clone() }, "refused"),
            (Reply::Retry { message: msg.clone() }, "retry"),
        ] {
            let val = serde_json::to_value(&reply).unwrap();
            prop_assert_eq!(val.get("status").and_then(|v| v.as_str()), Some(expected_status));
            let rt: Reply = serde_json::from_value(val).unwrap();
            match (&reply, &rt) {
                (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
                (
                    Reply::Refused { message: a },
                    Reply::Refused { message: b },
                )
                | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                    prop_assert_eq!(a, b);
                }
                _ => prop_assert!(false, "reply variant mismatch after JSON roundtrip"),
            }
        }
    }
}
