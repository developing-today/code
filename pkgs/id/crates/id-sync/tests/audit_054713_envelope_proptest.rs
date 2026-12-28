//! Property-based audit suite for `id-sync::envelope` (#4406, #8843, #10192).
//!
//! Covers friend-envelope signing and verification round-trips, sign-time
//! sender/key binding refusal, tamper detection across every signed field,
//! malformed hex signature/sender rejection, and `deny_unknown_fields` JSON
//! strictness (Refs #4406, #8843, #10192).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn account_id(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept)
    ]
}

proptest! {
    #[test]
    fn prop_signed_envelope_verifies_and_roundtrips_json(
        from_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        audience in "[a-z0-9._-]{1,24}",
        request in prop::option::of("[a-f0-9]{8,32}"),
        at in any::<u64>(),
    ) {
        let from_key = SigningKey::from_bytes(&from_seed);
        let to_key = SigningKey::from_bytes(&to_seed);
        let from_id = account_id(&from_key);
        let to_id = account_id(&to_key);

        let env = Envelope::signed(
            &from_key,
            kind,
            &from_id,
            &to_id,
            &audience,
            request.as_deref(),
            at,
        )
        .expect("signing with matching sender key must succeed");

        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env).expect("Envelope serializes");
        if request.is_none() {
            prop_assert!(!json.contains("\"request\""));
        }
        let decoded: Envelope = serde_json::from_str(&json).expect("Envelope deserializes");
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn prop_mismatched_sender_refused_at_sign_time(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        bad_str in "[^0-9a-fA-F]{1,16}",
        at in any::<u64>(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let other_id = account_id(&other);

        for sender in [other_id.as_str(), "", bad_str.as_str()] {
            let res = Envelope::signed(&key, kind, sender, &other_id, "world", None, at);
            prop_assert!(res.is_err(), "mismatched sender `{sender}` must fail at sign time");
        }
    }

    #[test]
    fn prop_mutating_any_signed_field_breaks_verification(
        from_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        audience in "[a-z0-9]{1,16}",
        at in any::<u64>(),
    ) {
        let from_key = SigningKey::from_bytes(&from_seed);
        let to_key = SigningKey::from_bytes(&to_seed);
        let env = Envelope::signed(
            &from_key,
            kind,
            &account_id(&from_key),
            &account_id(&to_key),
            &audience,
            Some("req-1"),
            at,
        )
        .expect("sign succeeds");

        let mut mut_kind = env.clone();
        mut_kind.kind = match kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(mut_kind.verify().is_err());

        let mut mut_aud = env.clone();
        mut_aud.audience.push('x');
        prop_assert!(mut_aud.verify().is_err());

        let mut mut_to = env.clone();
        mut_to.to.push('0');
        prop_assert!(mut_to.verify().is_err());

        let mut mut_at = env.clone();
        mut_at.at = at.wrapping_add(1);
        prop_assert!(mut_at.verify().is_err());

        let mut mut_req = env.clone();
        mut_req.request = None;
        prop_assert!(mut_req.verify().is_err());

        let mut mut_id = env;
        mut_id.id.push('a');
        prop_assert!(mut_id.verify().is_err());
    }

    #[test]
    fn prop_corrupted_signature_or_sender_hex_fails_verification(
        from_seed in any::<[u8; 32]>(),
        flip_pos in 0_usize..128,
    ) {
        let from_key = SigningKey::from_bytes(&from_seed);
        let from_id = account_id(&from_key);
        let env = Envelope::signed(
            &from_key,
            EnvelopeKind::FriendRequest,
            &from_id,
            &from_id,
            "home",
            None,
            42,
        )
        .expect("sign succeeds");

        let mut bad_sig = env.clone();
        let mut bytes = bad_sig.signature.into_bytes();
        bytes[flip_pos] = if bytes[flip_pos] == b'0' { b'1' } else { b'0' };
        bad_sig.signature = String::from_utf8(bytes).expect("valid ascii hex");
        prop_assert!(bad_sig.verify().is_err());

        let mut short_sig = env.clone();
        short_sig.signature.truncate(64);
        prop_assert!(short_sig.verify().is_err());

        let mut bad_from = env;
        bad_from.from = "zz".repeat(32);
        prop_assert!(bad_from.verify().is_err());
    }

    #[test]
    fn prop_deny_unknown_fields_rejects_extra_json_keys(
        from_seed in any::<[u8; 32]>(),
        extra_key in "[a-z]{1,12}_extra",
        extra_val in "[a-z0-9]{1,12}",
    ) {
        let from_key = SigningKey::from_bytes(&from_seed);
        let from_id = account_id(&from_key);
        let env = Envelope::signed(
            &from_key,
            EnvelopeKind::FriendAccept,
            &from_id,
            &from_id,
            "world",
            Some("req-42"),
            100,
        )
        .expect("sign succeeds");

        let mut val = serde_json::to_value(&env).expect("to_value succeeds");
        val.as_object_mut()
            .expect("Envelope serializes as JSON object")
            .insert(extra_key, serde_json::Value::String(extra_val));

        let res = serde_json::from_value::<Envelope>(val);
        prop_assert!(res.is_err(), "unknown JSON field must be rejected");
    }
}
