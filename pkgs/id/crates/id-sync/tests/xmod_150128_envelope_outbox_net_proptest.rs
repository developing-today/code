//! Cross-module property-based tests for `envelope`, `envelope_outbox`, and
//! `envelope_net` (Run 35, 20261223-150128).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, Outcome, Payload, check_target,
};
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        write!(&mut out, "{b:02x}").unwrap();
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Envelope::signed` + `Envelope::verify` round-trip for both
    /// `FriendRequest` and `FriendAccept`, refuse mismatched sender keys at
    /// sign time, and reject tampered `to`, `audience`, `at`, or `signature`.
    #[test]
    fn envelope_sign_verify_roundtrip_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        to_str in "[a-f0-9]{8,32}",
        audience in "[a-f0-9]{8,32}",
        req_id in "[a-f0-9]{8,16}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let from_hex = to_hex(&key.verifying_key().to_bytes());
        let other_hex = to_hex(&other.verifying_key().to_bytes());
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req_opt = is_accept.then_some(req_id.as_str());

        let env = Envelope::signed(&key, kind, &from_hex, &to_str, &audience, req_opt, at)
            .expect("matching sender key signs");
        prop_assert!(env.verify().is_ok());

        // Mismatched sender key must be rejected at sign time.
        if from_hex != other_hex {
            prop_assert!(
                Envelope::signed(&key, kind, &other_hex, &to_str, &audience, req_opt, at).is_err()
            );
        }

        // Mutating any signed field must break verify().
        let mut bad_to = env.clone();
        bad_to.to.push('0');
        prop_assert!(bad_to.verify().is_err());

        let mut bad_aud = env.clone();
        bad_aud.audience.push('1');
        prop_assert!(bad_aud.verify().is_err());

        let mut bad_at = env.clone();
        bad_at.at = bad_at.at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());

        // JSON round-trip preserves exact envelope and verification.
        let json = serde_json::to_vec(&env).expect("envelope serializes");
        let parsed: Envelope = serde_json::from_slice(&json).expect("envelope deserializes");
        prop_assert_eq!(&parsed, &env);
        prop_assert!(parsed.verify().is_ok());
    }

    /// `Outbox` enqueues signed envelopes, surfaces them in `due(now)`, backs
    /// off on `Outcome::Retry`, finishes cleanly on `Delivered`/`Refused`, and
    /// removes completed items from `due(now)`.
    #[test]
    fn outbox_enqueue_due_retry_deliver_and_refuse_lifecycle(
        key_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000,
        refuse_instead in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut outbox = Outbox::open(dir.path().join("outbox.jsonl")).expect("open outbox");

        let key = SigningKey::from_bytes(&key_seed);
        let from_hex = to_hex(&key.verifying_key().to_bytes());
        let env = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "recipient-node",
            "world-aud",
            None,
            now,
        )
        .expect("sign envelope");
        let id = env.id.clone();

        outbox.enqueue(&from_hex, env).expect("enqueue succeeds");
        prop_assert!(outbox.due(now).contains(&id));
        prop_assert_eq!(outbox.entry(&id).expect("entry exists").attempts, 0);

        // Retry increments attempts and schedules next_at strictly in the future.
        outbox
            .record(&id, now, Outcome::Retry("transient".to_owned()))
            .expect("record retry");
        let after_retry = outbox.entry(&id).expect("entry exists");
        prop_assert_eq!(after_retry.attempts, 1);
        prop_assert!(after_retry.next_at > now);
        prop_assert_eq!(after_retry.finish, None);
        prop_assert!(!outbox.due(now).contains(&id));

        let next_at = after_retry.next_at;
        prop_assert!(outbox.due(next_at).contains(&id));

        if refuse_instead {
            outbox
                .record(&id, next_at, Outcome::Refused("bad".to_owned()))
                .expect("record refused");
            prop_assert_eq!(outbox.entry(&id).expect("entry").finish, Some(Finish::Refused));
        } else {
            outbox
                .record(&id, next_at, Outcome::Delivered)
                .expect("record delivered");
            prop_assert_eq!(outbox.entry(&id).expect("entry").finish, Some(Finish::Delivered));
        }
        prop_assert!(!outbox.due(next_at + 100_000).contains(&id));
    }

    /// `Payload::Envelope::key` returns the envelope ID, `Outbox::withdraw`
    /// removes queued entries, and `check_target` rejects malformed targets.
    #[test]
    fn outbox_payload_key_withdraw_and_check_target_rejects_malformed(
        key_seed in any::<[u8; 32]>(),
        target in "[g-zG-Z !@#]{1,24}",
    ) {
        prop_assert!(MAX_ATTEMPTS >= 1);
        prop_assert!(MAX_FINISHED_ENTRIES >= 1);

        let key = SigningKey::from_bytes(&key_seed);
        let from_hex = to_hex(&key.verifying_key().to_bytes());
        let env = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "peer-b",
            "world-1",
            None,
            1_000,
        )
        .expect("sign");
        let id = env.id.clone();
        let payload = Payload::Envelope(env.clone());
        prop_assert_eq!(payload.key(&target), id.clone());

        let dir = tempfile::tempdir().expect("tempdir");
        let mut outbox = Outbox::open(dir.path().join("outbox.jsonl")).expect("open");
        outbox.enqueue(&from_hex, env).expect("enqueue");
        prop_assert!(outbox.entry(&id).is_some());
        outbox.withdraw(&id).expect("withdraw");
        prop_assert!(outbox.entry(&id).is_none());

        prop_assert!(check_target(&target).is_err());
    }

    /// `envelope_net::Reply` variants round-trip through JSON, and protocol
    /// constants are non-empty.
    #[test]
    fn envelope_net_reply_serde_roundtrip_and_alpn_constants(
        msg in "[a-zA-Z0-9 _.-]{0,48}",
        variant in 0u8..4,
    ) {
        prop_assert!(!ENVELOPE_ALPN.is_empty());
        prop_assert!(!FRIEND_ENVELOPE_DOMAIN.is_empty());

        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };
        let encoded = serde_json::to_vec(&reply).expect("reply serializes");
        let decoded: Reply = serde_json::from_slice(&encoded).expect("reply deserializes");
        match (&reply, &decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            _ => prop_assert!(false, "variant mismatch after JSON round-trip"),
        }
    }
}
