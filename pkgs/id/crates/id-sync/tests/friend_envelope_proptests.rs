//! Property-based tests for `id_sync::envelope`.
//!
//! Covers Ed25519 signing/verification invariants, JSON serialization
//! round-trips, sender-to-key binding enforcement, tamper sensitivity across
//! every signed field, and malformed hex error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn account_id(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn kind_strategy() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let first = chars.next().unwrap_or('0');
    let replacement = if first == '0' { '1' } else { '0' };
    let mut mutated = String::with_capacity(hex.len());
    mutated.push(replacement);
    mutated.extend(chars);
    mutated
}

proptest! {
    #[test]
    fn signed_envelope_verifies_and_round_trips_json(
        from_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        audience in "[a-z0-9_-]{1,32}",
        request in prop::option::of("[a-f0-9]{1,32}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&from_seed);
        let from = account_id(&key);
        let to = account_id(&SigningKey::from_bytes(&to_seed));

        let envelope = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        prop_assert!(envelope.verify().is_ok());
        prop_assert_eq!(envelope.id.len(), 32);
        prop_assert_eq!(envelope.signature.len(), 128);
        prop_assert_eq!(envelope.kind, kind);
        prop_assert_eq!(&envelope.from, &from);
        prop_assert_eq!(&envelope.to, &to);
        prop_assert_eq!(&envelope.audience, &audience);
        prop_assert_eq!(&envelope.request, &request);
        prop_assert_eq!(envelope.at, at);

        let encoded = serde_json::to_vec(&envelope).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        if request.is_none() {
            prop_assert!(value.get("request").is_none());
        } else {
            prop_assert_eq!(value.get("request").and_then(serde_json::Value::as_str), request.as_deref());
        }

        let decoded: Envelope = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &envelope);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn signed_enforces_sender_key_binding_and_accepts_uppercase_hex(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in kind_strategy(),
        at in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let from_a_upper = account_id(&key_a).to_ascii_uppercase();
        let from_b = account_id(&key_b);

        // Uppercase hex decoding to the same 32-byte verifying key is accepted.
        let upper_env = Envelope::signed(
            &key_a,
            kind,
            &from_a_upper,
            &from_b,
            "world-1",
            None,
            at,
        )
        .unwrap();
        prop_assert!(upper_env.verify().is_ok());

        // Mismatched sender key or malformed hex is refused at sign time.
        for bad_from in [from_b.as_str(), "", "not-hex", "abcd", &"aa".repeat(31)] {
            prop_assert!(
                Envelope::signed(&key_a, kind, bad_from, &from_b, "world-1", None, at).is_err()
            );
        }
    }

    #[test]
    fn tampering_any_signed_field_breaks_verification(
        from_seed in any::<[u8; 32]>(),
        to_seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        audience in "[a-z0-9_-]{1,24}",
        request in prop::option::of("[a-f0-9]{1,24}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&from_seed);
        let from = account_id(&key);
        let to = account_id(&SigningKey::from_bytes(&to_seed));
        let original = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        let mut bad_kind = original.clone();
        bad_kind.kind = match original.kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(bad_kind.verify().is_err());

        let mut bad_to = original.clone();
        bad_to.to.push('0');
        prop_assert!(bad_to.verify().is_err());

        let mut bad_audience = original.clone();
        bad_audience.audience.push('x');
        prop_assert!(bad_audience.verify().is_err());

        let mut bad_id = original.clone();
        bad_id.id = flip_first_hex_nibble(&original.id);
        prop_assert!(bad_id.verify().is_err());

        let mut bad_request = original.clone();
        bad_request.request = match &original.request {
            Some(r) => Some(format!("{r}0")),
            None => Some("00".to_owned()),
        };
        prop_assert!(bad_request.verify().is_err());

        let mut bad_at = original.clone();
        bad_at.at = original.at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());

        let mut bad_sig = original.clone();
        bad_sig.signature = flip_first_hex_nibble(&original.signature);
        prop_assert!(bad_sig.verify().is_err());
    }

    #[test]
    fn distinct_signings_generate_unique_nonces_and_signatures(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = account_id(&key);
        let first = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, &from, "home", None, at).unwrap();
        let second = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, &from, "home", None, at).unwrap();

        prop_assert_ne!(&first.id, &second.id);
        prop_assert_ne!(&first.signature, &second.signature);
        prop_assert!(first.verify().is_ok());
        prop_assert!(second.verify().is_ok());
    }

    #[test]
    fn malformed_sender_or_signature_hex_fails_verify(
        bad_from in "[g-z0-9]{0,20}",
        bad_sig in "[g-z0-9]{0,20}",
    ) {
        let envelope = Envelope {
            kind: EnvelopeKind::FriendRequest,
            from: bad_from,
            to: "00".repeat(32),
            audience: "home".to_owned(),
            id: "11".repeat(16),
            request: None,
            at: 1,
            signature: bad_sig,
        };
        prop_assert!(envelope.verify().is_err());
    }
}
