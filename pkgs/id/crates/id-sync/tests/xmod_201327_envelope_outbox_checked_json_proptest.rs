//! Cross-module property-based tests for `envelope`, `envelope_outbox`,
//! and duplicate-key JSON rejection (`id_core::json_unique` / `checked_json` contract).
//!
//! Producer batch `20261223-201327` (Rank #3, seed `fb7f7b4a016b1a5c`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome, Payload};
use proptest::prelude::*;
use tempfile::TempDir;

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #[test]
    fn envelope_sign_verify_tamper_rejection_and_json_roundtrip(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        kind in arb_envelope_kind(),
        audience in "[a-z0-9_-]{2,20}",
        req_id in prop::option::of("[a-f0-9]{8,16}"),
        at in 1u64..2_000_000_000,
    ) {
        prop_assume!(sender_seed != other_seed);
        let sk = SigningKey::from_bytes(&sender_seed);
        let other_sk = SigningKey::from_bytes(&other_seed);
        let from_hex = hex_encode_32(&sk.verifying_key().to_bytes());
        let other_hex = hex_encode_32(&other_sk.verifying_key().to_bytes());
        let to_hex = hex_encode_32(&SigningKey::from_bytes(&to_seed).verifying_key().to_bytes());

        // Mismatched `from` vs signing key is refused at sign time.
        prop_assert!(
            Envelope::signed(&sk, kind, &other_hex, &to_hex, &audience, req_id.as_deref(), at)
                .is_err()
        );

        let env = Envelope::signed(&sk, kind, &from_hex, &to_hex, &audience, req_id.as_deref(), at)
            .expect("valid envelope signs");
        prop_assert!(env.verify().is_ok());

        let json_bytes = serde_json::to_vec(&env).expect("envelope serializes to json");
        let parsed: Envelope = from_slice_without_duplicate_keys(&json_bytes)
            .expect("unique-key json parser accepts canonical envelope");
        prop_assert_eq!(&parsed, &env);
        prop_assert!(parsed.verify().is_ok());

        // Tampering with audience invalidates the signature.
        let mut tampered = env;
        tampered.audience.push('x');
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn duplicate_json_key_rejected_for_envelope_payloads(
        sender_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        audience in "[a-z0-9]{2,12}",
        at in 1u64..1_000_000,
    ) {
        let sk = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_encode_32(&sk.verifying_key().to_bytes());
        let to_hex = hex_encode_32(&SigningKey::from_bytes(&to_seed).verifying_key().to_bytes());

        let env = Envelope::signed(
            &sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            &audience,
            None,
            at,
        )
        .expect("envelope signs");

        let raw = serde_json::to_string(&env).expect("serializes");
        // Inject a duplicate `audience` key at the start of the JSON object.
        let dup_json = format!(r#"{{"audience":"spoofed",{}"#, &raw[1..]);
        let res: Result<Envelope, _> = from_slice_without_duplicate_keys(dup_json.as_bytes());
        prop_assert!(res.is_err());
    }

    #[test]
    fn outbox_enqueue_retry_deliver_and_durable_reopen_roundtrip(
        sender_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        audience in "[a-z0-9]{2,12}",
        now in 1_000u64..100_000,
    ) {
        let sk = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_encode_32(&sk.verifying_key().to_bytes());
        let to_hex = hex_encode_32(&SigningKey::from_bytes(&to_seed).verifying_key().to_bytes());

        let env = Envelope::signed(
            &sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            &audience,
            None,
            now,
        )
        .expect("envelope signs");
        let id = env.id.clone();

        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");

        let mut outbox = Outbox::open(&path).expect("outbox opens");
        outbox.enqueue(&to_hex, env.clone()).expect("enqueue succeeds");
        prop_assert_eq!(Payload::Envelope(env).key(&to_hex), id.clone());
        prop_assert!(outbox.due(now).contains(&id));

        outbox
            .record(&id, now, Outcome::Retry("transient".to_owned()))
            .expect("retry records");
        let after_retry = outbox.entry(&id).expect("entry exists");
        prop_assert_eq!(after_retry.attempts, 1);
        prop_assert!(after_retry.finish.is_none());

        outbox
            .record(&id, now + 10_000, Outcome::Delivered)
            .expect("delivered records");
        let finished = outbox.entry(&id).expect("finished entry exists");
        prop_assert_eq!(finished.finish, Some(Finish::Delivered));
        prop_assert!(!outbox.due(now + 20_000).contains(&id));

        // Reopening from disk replays the exact state.
        let reopened = Outbox::open(&path).expect("reopen succeeds");
        let replayed = reopened.entry(&id).expect("replayed entry exists");
        prop_assert_eq!(replayed.finish, Some(Finish::Delivered));
        prop_assert_eq!(replayed.attempts, finished.attempts);
    }

    #[test]
    fn outbox_max_attempts_gives_up_and_withdraw_removes_entry(
        sender_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        now in 1_000u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_encode_32(&sk.verifying_key().to_bytes());
        let to_hex = hex_encode_32(&SigningKey::from_bytes(&to_seed).verifying_key().to_bytes());

        let env_giveup = Envelope::signed(
            &sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            "world-a",
            None,
            now,
        )
        .expect("envelope 1 signs");
        let env_withdraw = Envelope::signed(
            &sk,
            EnvelopeKind::FriendAccept,
            &from_hex,
            &to_hex,
            "world-a",
            Some(&env_giveup.id),
            now,
        )
        .expect("envelope 2 signs");

        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");
        let mut outbox = Outbox::open(&path).expect("outbox opens");
        // Production check_target requires a real node ID (64-hex) or an
        // endpoint ticket; use the envelope recipient's node ID hex.
        outbox.enqueue(&to_hex, env_giveup.clone()).expect("enqueue 1");
        outbox.enqueue(&to_hex, env_withdraw.clone()).expect("enqueue 2");

        for i in 0..MAX_ATTEMPTS {
            outbox
                .record(&env_giveup.id, now + u64::from(i) * 1000, Outcome::Retry("err".to_owned()))
                .expect("retry records");
        }
        let gave_up = outbox.entry(&env_giveup.id).expect("entry exists");
        prop_assert_eq!(gave_up.finish, Some(Finish::GaveUp));

        outbox.withdraw(&env_withdraw.id).expect("withdraw succeeds");
        prop_assert!(outbox.entry(&env_withdraw.id).is_none());
    }
}
