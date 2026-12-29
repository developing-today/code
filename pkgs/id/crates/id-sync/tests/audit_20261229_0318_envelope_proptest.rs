//! Property-based integration tests for `id_sync::envelope` (Crate Audit 1A).
//!
//! Covers `Envelope::signed` and `Envelope::verify` round-trips, fresh 32-char
//! hex ID generation, sender-key binding refusal at sign time (`#8843`), field
//! tamper detection, JSON round-trips with `skip_serializing_if` on `request`,
//! and `#[serde(deny_unknown_fields)]` rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn account_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn kind_strategy() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Signed friend envelopes verify cleanly, mint 32-char lowercase hex IDs,
    /// round-trip through JSON (omitting `request` when `None`), reject unknown
    /// JSON fields, and fail `verify()` on any field mutation.
    #[test]
    fn envelope_sign_verify_json_round_trip_and_tamper_detection(
        sender_seed in any::<[u8; 32]>(),
        recipient_seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        audience in "[a-z0-9_-]{1,32}",
        request in prop::option::of("[a-f0-9]{32}"),
        at in any::<u64>(),
    ) {
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let recipient_key = SigningKey::from_bytes(&recipient_seed);
        let from = account_hex(&sender_key);
        let to = account_hex(&recipient_key);

        let env = Envelope::signed(
            &sender_key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        prop_assert_eq!(env.id.len(), 32);
        prop_assert!(env.id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        // JSON round-trip preserves exact envelope and respects skip_serializing_if.
        let json = serde_json::to_string(&env).unwrap();
        if request.is_none() {
            prop_assert!(!json.contains("\"request\""));
        } else {
            prop_assert!(json.contains("\"request\""));
        }
        let decoded: Envelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        // Unknown fields are rejected by #[serde(deny_unknown_fields)].
        let mut val = serde_json::to_value(&env).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<Envelope>(val).is_err());

        // Tampering timestamp or kind invalidates the signature.
        let mut bad_at = env.clone();
        bad_at.at = at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());

        let mut bad_kind = env.clone();
        bad_kind.kind = match kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(bad_kind.verify().is_err());

        // Tampering audience invalidates the signature.
        let mut bad_aud = env;
        bad_aud.audience.push('x');
        prop_assert!(bad_aud.verify().is_err());
    }

    /// `Envelope::signed` refuses any `from` string whose decoded bytes do not
    /// equal `key.verifying_key().to_bytes()`.
    #[test]
    fn envelope_sign_refuses_mismatched_or_malformed_sender(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        bad_from in "[g-z]{1,20}",
        kind in kind_strategy(),
        at in any::<u64>(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let other_from = account_hex(&other);

        prop_assert!(Envelope::signed(&key, kind, &other_from, &other_from, "world", None, at).is_err());
        prop_assert!(Envelope::signed(&key, kind, &bad_from, &other_from, "world", None, at).is_err());
    }
}
