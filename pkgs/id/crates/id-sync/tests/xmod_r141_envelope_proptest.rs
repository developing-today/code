//! Property-based tests for `envelope`.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn to_hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02X}");
    }
    out
}

proptest! {
    #[test]
    fn envelope_signed_verify_and_json_roundtrip(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        is_accept in any::<bool>(),
        uppercase_from in any::<bool>(),
        to in "[a-z0-9_-]{1,24}",
        audience in "[a-z0-9_-]{1,24}",
        request_id in prop::option::of("[a-f0-9]{8,32}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&sender_seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let from = if uppercase_from {
            to_hex_upper(&pub_bytes)
        } else {
            to_hex_lower(&pub_bytes)
        };
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };

        let env_res = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request_id.as_deref(),
            at,
        );
        prop_assert!(env_res.is_ok());
        if let Ok(env) = env_res {
            prop_assert_eq!(env.kind, kind);
            prop_assert_eq!(&env.from, &from);
            prop_assert_eq!(&env.to, &to);
            prop_assert_eq!(&env.audience, &audience);
            prop_assert_eq!(&env.request, &request_id);
            prop_assert_eq!(env.at, at);
            prop_assert_eq!(env.id.len(), 32);
            prop_assert_eq!(env.signature.len(), 128);
            prop_assert!(env.verify().is_ok());

            let json_res = serde_json::to_string(&env);
            prop_assert!(json_res.is_ok());
            if let Ok(json) = json_res {
                if request_id.is_none() {
                    prop_assert!(!json.contains(""request""));
                }
                let parsed: Result<Envelope, _> = serde_json::from_str(&json);
                prop_assert!(parsed.is_ok());
                if let Ok(roundtripped) = parsed {
                    prop_assert_eq!(&roundtripped, &env);
                    prop_assert!(roundtripped.verify().is_ok());
                }
            }
        }

        // Signing fails when `from` names a different key or non-hex string.
        let other_pub = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        if other_pub != pub_bytes {
            let wrong_from = to_hex_lower(&other_pub);
            prop_assert!(
                Envelope::signed(&key, kind, &wrong_from, &to, &audience, None, at).is_err()
            );
        }
        prop_assert!(
            Envelope::signed(&key, kind, "not-a-hex-key", &to, &audience, None, at).is_err()
        );
    }

    #[test]
    fn envelope_verify_rejects_any_field_tampering_and_malformed_hex(
        sender_seed in any::<[u8; 32]>(),
        at in any::<u64>(),
        delta in 1u64..1_000u64,
    ) {
        let key = SigningKey::from_bytes(&sender_seed);
        let from = to_hex_lower(&key.verifying_key().to_bytes());
        let env_res = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &from,
            "recipient-1",
            "world-1",
            None,
            at,
        );
        prop_assert!(env_res.is_ok());
        if let Ok(env) = env_res {
            let mut t_kind = env.clone();
            t_kind.kind = EnvelopeKind::FriendAccept;
            prop_assert!(t_kind.verify().is_err());

            let mut t_to = env.clone();
            t_to.to.push('x');
            prop_assert!(t_to.verify().is_err());

            let mut t_aud = env.clone();
            t_aud.audience.push('y');
            prop_assert!(t_aud.verify().is_err());

            let mut t_req = env.clone();
            t_req.request = Some(String::from("injected"));
            prop_assert!(t_req.verify().is_err());

            let mut t_at = env.clone();
            t_at.at = at.wrapping_add(delta);
            prop_assert!(t_at.verify().is_err());

            let mut t_sig = env.clone();
            let first = t_sig.signature.as_bytes()[0];
            let flipped = if first == b'0' { '1' } else { '0' };
            t_sig.signature.replace_range(0..1, &flipped.to_string());
            prop_assert!(t_sig.verify().is_err());

            let mut bad_from = env.clone();
            bad_from.from = String::from("zzzz");
            prop_assert!(bad_from.verify().is_err());

            let mut bad_sig = env;
            bad_sig.signature = String::from("short");
            prop_assert!(bad_sig.verify().is_err());
        }
    }

    #[test]
    fn envelope_signed_generates_fresh_nonces_and_deterministic_body_encoding(
        sender_seed in any::<[u8; 32]>(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&sender_seed);
        let from = to_hex_lower(&key.verifying_key().to_bytes());

        let e1 = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, "bob", "world", None, at);
        let e2 = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, "bob", "world", None, at);
        prop_assert!(e1.is_ok() && e2.is_ok());
        if let (Ok(a), Ok(b)) = (e1, e2) {
            prop_assert_ne!(&a.id, &b.id);
            prop_assert!(a.verify().is_ok());
            prop_assert!(b.verify().is_ok());

            let body1 = serde_json::to_vec(&a.body());
            let body2 = serde_json::to_vec(&a.body());
            prop_assert!(body1.is_ok() && body2.is_ok());
            prop_assert_eq!(body1.ok(), body2.ok());
        }
    }
}
