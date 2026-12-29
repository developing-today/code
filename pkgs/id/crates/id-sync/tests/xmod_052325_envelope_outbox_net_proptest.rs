//! Property-based tests for `envelope`, `envelope_outbox`, and `envelope_net`
//! signing, durable queue state transitions, and wire reply codecs.

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_net::Reply;
use id_sync::envelope_outbox::{Finish, Outbox, Outcome, Payload, check_target};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #[test]
    fn envelope_signed_verifies_roundtrips_json_and_rejects_tamper(
        seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        kind in arb_kind(),
        to in "[a-f0-9]{8,24}",
        audience in "[a-z0-9_-]{3,16}",
        request in prop::option::of("[a-f0-9]{8,16}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_hex = hex_lower(&key.verifying_key().to_bytes());

        let env = match Envelope::signed(
            &key,
            kind,
            &from_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err}"))),
        };

        prop_assert!(env.verify().is_ok());

        let json = match serde_json::to_vec(&env) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: Envelope = match serde_json::from_slice(&json) {
            Ok(decoded) => decoded,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered = env.clone();
        tampered.at = tampered.at.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());

        let other_key = SigningKey::from_bytes(&other_seed);
        let other_hex = hex_lower(&other_key.verifying_key().to_bytes());
        if other_hex != from_hex {
            prop_assert!(
                Envelope::signed(
                    &key,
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
    }

    #[test]
    fn outbox_enqueue_retry_finish_persists_across_reopen(
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..10_000_000_u64,
        retry_reason in "[a-z ]{3,20}",
        deliver_after_retry in any::<bool>(),
    ) {
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let journal = dir.path().join("outbox.jsonl");
        let target = iroh::SecretKey::from_bytes(&target_seed).public().to_string();
        prop_assert!(check_target(&target).is_ok());

        let key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&key.verifying_key().to_bytes());
        let env = match Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from_hex,
            "recipient",
            "world-1",
            None,
            now,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err}"))),
        };
        let env_id = env.id.clone();
        prop_assert_eq!(Payload::Envelope(env.clone()).key(&target), env_id.clone());

        let mut outbox = match Outbox::open(&journal) {
            Ok(outbox) => outbox,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        prop_assert!(outbox.enqueue(&target, env).is_ok());
        prop_assert_eq!(outbox.due(now), vec![env_id.clone()]);

        prop_assert!(
            outbox
                .record(&env_id, now, Outcome::Retry(retry_reason.clone()))
                .is_ok()
        );
        // Once attempted, withdraw must fail.
        prop_assert!(outbox.withdraw(&env_id).is_err());

        let entry_after_retry = match outbox.entry(&env_id) {
            Some(entry) => entry.clone(),
            None => return Err(TestCaseError::fail("entry missing after retry")),
        };
        prop_assert_eq!(entry_after_retry.attempts, 1);
        prop_assert!(entry_after_retry.next_at > now);
        prop_assert_eq!(entry_after_retry.last_error.as_deref(), Some(retry_reason.as_str()));
        prop_assert_eq!(entry_after_retry.finish, None);

        let finish_outcome = if deliver_after_retry {
            Outcome::Delivered
        } else {
            Outcome::Refused("rejected".to_owned())
        };
        let expected_finish = if deliver_after_retry {
            Finish::Delivered
        } else {
            Finish::Refused
        };
        prop_assert!(
            outbox
                .record(&env_id, entry_after_retry.next_at, finish_outcome)
                .is_ok()
        );
        prop_assert!(outbox.due(u64::MAX).is_empty());

        let reopened = match Outbox::open(&journal) {
            Ok(reopened) => reopened,
            Err(err) => return Err(TestCaseError::fail(format!("reopen failed: {err}"))),
        };
        let persisted = match reopened.entry(&env_id) {
            Some(entry) => entry,
            None => return Err(TestCaseError::fail("entry missing after reopen")),
        };
        prop_assert_eq!(persisted.finish, Some(expected_finish));
        prop_assert_eq!(persisted.attempts, 2);
    }

    #[test]
    fn outbox_check_target_rejects_malformed_and_withdraw_removes_unattempted(
        bad_target in "[!@#$%^&*() ]{1,24}",
        sender_seed in prop::array::uniform32(any::<u8>()),
        target_seed in prop::array::uniform32(any::<u8>()),
        now in 0_u64..10_000_000_u64,
    ) {
        prop_assert!(check_target(&bad_target).is_err());

        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let journal = dir.path().join("outbox.jsonl");
        let target = iroh::SecretKey::from_bytes(&target_seed).public().to_string();
        let key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&key.verifying_key().to_bytes());
        let env = match Envelope::signed(
            &key,
            EnvelopeKind::FriendAccept,
            &from_hex,
            "recipient",
            "world-1",
            Some("req-1"),
            now,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err}"))),
        };
        let env_id = env.id.clone();

        let mut outbox = match Outbox::open(&journal) {
            Ok(outbox) => outbox,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        prop_assert!(outbox.enqueue(&target, env).is_ok());
        prop_assert!(outbox.withdraw(&env_id).is_ok());
        prop_assert!(outbox.entry(&env_id).is_none());
        prop_assert!(outbox.due(now).is_empty());
    }

    #[test]
    fn envelope_net_reply_json_roundtrips_all_variants(
        msg in "[a-zA-Z0-9 _:-]{0,40}",
        tag in 0_u8..4_u8,
    ) {
        let reply = match tag {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };
        let bytes = match serde_json::to_vec(&reply) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("serialize reply failed: {err}"))),
        };
        let decoded: Reply = match serde_json::from_slice(&bytes) {
            Ok(decoded) => decoded,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize reply failed: {err}"))),
        };
        match (reply, decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            (left, right) => {
                return Err(TestCaseError::fail(format!(
                    "reply variant mismatch: {left:?} vs {right:?}"
                )));
            }
        }
    }
}
