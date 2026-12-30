//! Property-based tests for `id_sync::envelope`.
//!
//! Covers Ed25519 signing/verification round-trips, sender-key binding at sign
//! time, single-field tamper detection across every canonical `SignedBody`
//! field, uppercase sender hex consistency, malformed key/signature rejection,
//! and strict JSON `deny_unknown_fields` / `EnvelopeKind` deserialization.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

fn kind_strategy() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

const fn flip_kind(kind: EnvelopeKind) -> EnvelopeKind {
    match kind {
        EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
        EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
    }
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let Some(first) = chars.next() else {
        return "0".to_owned();
    };
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signed_envelope_verifies_and_roundtrips_json(
        seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        to in "[a-f0-9]{1,64}",
        audience in "[a-z0-9_-]{1,32}",
        request in prop::option::of("[a-f0-9]{1,32}"),
        at in any::<u64>(),
    ) {
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");

        let key = SigningKey::from_bytes(&seed);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let signed = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        );
        prop_assert!(signed.is_ok());

        if let Ok(env) = signed {
            prop_assert_eq!(env.kind, kind);
            prop_assert_eq!(env.from.as_str(), from.as_str());
            prop_assert_eq!(env.to.as_str(), to.as_str());
            prop_assert_eq!(env.audience.as_str(), audience.as_str());
            prop_assert_eq!(env.request.as_deref(), request.as_deref());
            prop_assert_eq!(env.at, at);
            prop_assert_eq!(env.id.len(), 32);
            prop_assert_eq!(env.signature.len(), 128);
            prop_assert!(env.verify().is_ok());

            let encoded = serde_json::to_string(&env);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded = serde_json::from_str::<Envelope>(&json_str);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(&roundtripped, &env);
                    prop_assert!(roundtripped.verify().is_ok());
                }
            }

            let val = serde_json::to_value(&env);
            prop_assert!(val.is_ok());
            if let Ok(obj) = val {
                prop_assert_eq!(obj.get("request").is_some(), request.is_some());
            }
        }
    }

    #[test]
    fn prop_mismatched_or_malformed_sender_rejected_at_sign_time(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in kind_strategy(),
        bad_non_hex in "[g-z]{1,32}",
        at in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let from_b = hex_lower(&key_b.verifying_key().to_bytes());
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        for wrong_from in [from_b.as_str(), bad_non_hex.as_str(), ""] {
            let res = Envelope::signed(&key_a, kind, wrong_from, "recipient", "world-1", None, at);
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn prop_tampering_any_signed_field_breaks_verification(
        seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        to in "[a-f0-9]{4,32}",
        audience in "[a-z0-9_-]{1,24}",
        request in prop::option::of("[a-f0-9]{4,24}"),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let signed = Envelope::signed(&key, kind, &from, &to, &audience, request.as_deref(), at);
        prop_assert!(signed.is_ok());

        if let Ok(env) = signed {
            let mut m_kind = env.clone();
            m_kind.kind = flip_kind(env.kind);
            prop_assert!(m_kind.verify().is_err());

            let mut m_to = env.clone();
            m_to.to.push('0');
            prop_assert!(m_to.verify().is_err());

            let mut m_aud = env.clone();
            m_aud.audience.push('x');
            prop_assert!(m_aud.verify().is_err());

            let mut m_id = env.clone();
            m_id.id = flip_first_hex_nibble(&env.id);
            prop_assert!(m_id.verify().is_err());

            let mut m_req = env.clone();
            m_req.request = match &env.request {
                Some(_) => None,
                None => Some("00".to_owned()),
            };
            prop_assert!(m_req.verify().is_err());

            let mut m_at = env.clone();
            m_at.at = env.at.wrapping_add(1);
            prop_assert!(m_at.verify().is_err());

            let mut m_sig = env;
            m_sig.signature = flip_first_hex_nibble(&m_sig.signature);
            prop_assert!(m_sig.verify().is_err());
        }
    }

    #[test]
    fn prop_uppercase_sender_hex_signs_and_verifies_consistently(
        seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let upper_from = hex_upper(&key.verifying_key().to_bytes());
        let lower_from = hex_lower(&key.verifying_key().to_bytes());

        let signed = Envelope::signed(&key, kind, &upper_from, "dest", "world-upper", None, at);
        prop_assert!(signed.is_ok());
        if let Ok(mut env) = signed {
            prop_assert_eq!(env.from.as_str(), upper_from.as_str());
            prop_assert!(env.verify().is_ok());

            // Changing case of `from` after signing mutates SignedBody and must fail verify.
            if upper_from != lower_from {
                env.from = lower_from;
                prop_assert!(env.verify().is_err());
            }
        }
    }

    #[test]
    fn prop_malformed_from_or_signature_fails_verify(
        bad_from in "[a-f0-9]{0,62}",
        bad_sig in "[a-f0-9]{0,126}",
        kind in kind_strategy(),
        at in any::<u64>(),
    ) {
        let env = Envelope {
            kind,
            from: bad_from,
            to: "bb".repeat(32),
            audience: "world-bad".to_owned(),
            id: "cc".repeat(16),
            request: None,
            at,
            signature: bad_sig,
        };
        prop_assert!(env.verify().is_err());
    }

    #[test]
    fn prop_serde_rejects_unknown_fields_and_unknown_kind_variants(
        seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        extra_key in "[a-z]{3,12}",
        bad_variant in "[a-z]{3,12}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let signed = Envelope::signed(&key, kind, &from, "peer-to", "world-serde", None, at);
        prop_assert!(signed.is_ok());

        if let Ok(env) = signed {
            let val = serde_json::to_value(&env);
            prop_assert!(val.is_ok());
            if let Ok(mut v) = val
                && let Some(map) = v.as_object_mut()
            {
                map.insert(format!("extra_{extra_key}"), serde_json::json!(true));
                prop_assert!(serde_json::from_value::<Envelope>(v).is_err());
            }
        }

        let bad_kind_json = format!(""unknown_{bad_variant}"");
        prop_assert!(serde_json::from_str::<EnvelopeKind>(&bad_kind_json).is_err());
    }
}
