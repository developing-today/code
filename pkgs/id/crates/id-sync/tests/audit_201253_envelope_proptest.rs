//! Property-based tests for `id_sync::envelope` (Crate Audit 1A).
//!
//! Verifies `Envelope::signed` and `Envelope::verify` across `FriendRequest`
//! and `FriendAccept`, sender-key binding enforcement, JSON serialization
//! round-trips, and tamper rejection across every signed field.

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_sign_verify_json_roundtrip_and_field_tamper_rejection(
        sender_seed in prop::array::uniform32(any::<u8>()),
        recipient_seed in prop::array::uniform32(any::<u8>()),
        kind in arb_kind(),
        audience in "[a-z0-9_-]{1,20}",
        request_id in prop::option::of("[a-z0-9]{4,16}"),
        at in any::<u64>(),
        uppercase_from in any::<bool>(),
    ) {
        prop_assume!(sender_seed != recipient_seed);
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");

        let sender_key = SigningKey::from_bytes(&sender_seed);
        let recipient_key = SigningKey::from_bytes(&recipient_seed);
        let from_lower = encode_hex(&sender_key.verifying_key().to_bytes());
        let from_arg = if uppercase_from {
            from_lower.to_uppercase()
        } else {
            from_lower.clone()
        };
        let to_hex = encode_hex(&recipient_key.verifying_key().to_bytes());

        let env = Envelope::signed(
            &sender_key,
            kind,
            &from_arg,
            &to_hex,
            &audience,
            request_id.as_deref(),
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;

        prop_assert!(env.verify().is_ok());
        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(&env.audience, &audience);
        prop_assert_eq!(&env.request, &request_id);

        let json = serde_json::to_string(&env)
            .map_err(|err| TestCaseError::fail(format!("serde_json encode failed: {err}")))?;
        let decoded: Envelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("serde_json decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let mut bad_to = env.clone();
        bad_to.to = from_lower;
        prop_assert!(bad_to.verify().is_err());

        let mut bad_audience = env.clone();
        bad_audience.audience.push('x');
        prop_assert!(bad_audience.verify().is_err());

        let mut bad_at = env.clone();
        bad_at.at = at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());

        let mut bad_kind = env.clone();
        bad_kind.kind = match kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(bad_kind.verify().is_err());

        let mut bad_sig = env;
        bad_sig.signature = "00".repeat(64);
        prop_assert!(bad_sig.verify().is_err());
    }

    #[test]
    fn envelope_rejects_mismatched_or_invalid_sender_at_sign_time(
        sender_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        kind in arb_kind(),
        bad_from in "[g-z]{1,16}",
        at in any::<u64>(),
    ) {
        prop_assume!(sender_seed != other_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let other_hex = encode_hex(
            &SigningKey::from_bytes(&other_seed)
                .verifying_key()
                .to_bytes(),
        );

        prop_assert!(
            Envelope::signed(&sender_key, kind, &other_hex, &other_hex, "home", None, at).is_err()
        );
        prop_assert!(
            Envelope::signed(&sender_key, kind, &bad_from, &other_hex, "home", None, at).is_err()
        );
        prop_assert!(
            Envelope::signed(&sender_key, kind, "", &other_hex, "home", None, at).is_err()
        );
    }
}
