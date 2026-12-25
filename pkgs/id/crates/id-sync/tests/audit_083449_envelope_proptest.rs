#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::envelope` (Run 76, seed `b91a8fe8606de3ea`).

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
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
        Just(EnvelopeKind::FriendAccept)
    ]
}

proptest! {
    #[test]
    fn signed_envelope_verifies_and_round_trips_json(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[a-f0-9]{1,64}",
        audience in "[a-z0-9_-]{1,32}",
        request in proptest::option::of("[a-f0-9]{1,32}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from_lower = to_hex(&key.verifying_key().to_bytes());
        let env = Envelope::signed(
            &key,
            kind,
            &from_lower,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(env.from.as_str(), from_lower.as_str());
        prop_assert_eq!(env.to.as_str(), to.as_str());
        prop_assert_eq!(env.audience.as_str(), audience.as_str());
        prop_assert_eq!(env.request.as_deref(), request.as_deref());
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        // JSON round-trip preserves exact envelope and signature validity.
        let json = serde_json::to_string(&env).unwrap();
        if request.is_none() {
            prop_assert!(!json.contains("\"request\""));
        }
        let decoded: Envelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn signed_accepts_uppercase_hex_from_and_rejects_wrong_key(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in arb_kind(),
        at in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let from_upper = to_hex(&key_a.verifying_key().to_bytes()).to_ascii_uppercase();

        let env = Envelope::signed(&key_a, kind, &from_upper, "peer-b", "world-1", None, at).unwrap();
        prop_assert!(env.verify().is_ok());

        if key_a.verifying_key() != key_b.verifying_key() {
            let wrong_from = to_hex(&key_b.verifying_key().to_bytes());
            prop_assert!(Envelope::signed(&key_a, kind, &wrong_from, "peer-b", "world-1", None, at).is_err());
        }
        prop_assert!(Envelope::signed(&key_a, kind, "not-hex", "peer-b", "world-1", None, at).is_err());
    }

    #[test]
    fn verify_rejects_any_tampered_field_or_malformed_signature(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[a-z0-9]{1,24}",
        audience in "[a-z0-9]{1,24}",
        request in proptest::option::of("[a-z0-9]{1,16}"),
        at in any::<u64>(),
        tamper in 0u8..8u8,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = to_hex(&key.verifying_key().to_bytes());
        let env = Envelope::signed(&key, kind, &from, &to, &audience, request.as_deref(), at).unwrap();

        let mut mutated = env;
        match tamper {
            0 => {
                mutated.kind = match mutated.kind {
                    EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
                    EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
                };
            }
            1 => mutated.to.push('x'),
            2 => mutated.audience.push('x'),
            3 => mutated.id.push('0'),
            4 => {
                mutated.request = match mutated.request {
                    Some(mut r) => {
                        r.push('x');
                        Some(r)
                    }
                    None => Some("injected".to_owned()),
                };
            }
            5 => mutated.at = mutated.at.wrapping_add(1),
            6 => mutated.signature = "deadbeef".to_owned(),
            _ => {
                let mut sig_bytes: Vec<u8> = mutated.signature.into_bytes();
                sig_bytes[0] = if sig_bytes[0] == b'0' { b'1' } else { b'0' };
                mutated.signature = String::from_utf8(sig_bytes).unwrap();
            }
        }
        prop_assert!(mutated.verify().is_err());
    }

    #[test]
    fn fresh_signed_envelopes_have_distinct_ids(
        seed in any::<[u8; 32]>(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = to_hex(&key.verifying_key().to_bytes());
        let e1 = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, "b", "w", None, at).unwrap();
        let e2 = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, "b", "w", None, at).unwrap();
        prop_assert_ne!(e1.id, e2.id);
        prop_assert_ne!(e1.signature, e2.signature);
    }
}

#[test]
fn friend_envelope_domain_constant_is_stable() {
    assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
}
