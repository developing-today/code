#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::envelope`] (Run 115).
//!
//! Covers Ed25519 friend-envelope signing and strict verification round-trips,
//! case-insensitive sender key decoding, wrong-sender rejection at sign time,
//! single-field tamper detection across every signed field and signature nibble,
//! canonical `SignedBody` serialization determinism, and `#[serde(deny_unknown_fields)]`
//! / `skip_serializing_if` wire contract invariants.
//!
//! Refs #4406, #8843, #10192.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_encode_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_encode_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn flip_kind(kind: EnvelopeKind) -> EnvelopeKind {
    match kind {
        EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
        EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
    }
}

fn arb_ascii_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,48}"
}

fn flip_hex_nibble(hex: &str, idx: usize) -> String {
    let mut bytes = hex.as_bytes().to_vec();
    let pos = idx % bytes.len();
    bytes[pos] = match bytes[pos] {
        b'0' => b'1',
        _ => b'0',
    };
    String::from_utf8(bytes).unwrap()
}

proptest! {
    #[test]
    fn signed_envelope_roundtrips_verify_and_has_expected_lengths(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_ascii_id(),
        audience in arb_ascii_id(),
        request in proptest::option::of(arb_ascii_id()),
        at in any::<u64>(),
        uppercase_from in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let from = if uppercase_from {
            hex_encode_upper(&pub_bytes)
        } else {
            hex_encode_lower(&pub_bytes)
        };

        let env = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(&env.from, &from);
        prop_assert_eq!(&env.to, &to);
        prop_assert_eq!(&env.audience, &audience);
        prop_assert_eq!(&env.request, &request);
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        // Canonical body serialization is deterministic.
        let b1 = serde_json::to_vec(&env.body()).unwrap();
        let b2 = serde_json::to_vec(&env.body()).unwrap();
        prop_assert_eq!(b1, b2);
    }

    #[test]
    fn signing_rejects_mismatched_or_malformed_sender(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_ascii_id(),
        audience in arb_ascii_id(),
        at in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();
        prop_assume!(pub_a != pub_b);

        let other_from = hex_encode_lower(&pub_b);
        prop_assert!(Envelope::signed(&key_a, kind, &other_from, &to, &audience, None, at).is_err());

        // Truncated hex, non-hex, and empty string must all fail at sign time.
        let short_from = &other_from[..62];
        prop_assert!(Envelope::signed(&key_a, kind, short_from, &to, &audience, None, at).is_err());
        prop_assert!(Envelope::signed(&key_a, kind, "zzzz", &to, &audience, None, at).is_err());
        prop_assert!(Envelope::signed(&key_a, kind, "", &to, &audience, None, at).is_err());
    }

    #[test]
    fn single_field_or_signature_tamper_breaks_verification(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_ascii_id(),
        audience in arb_ascii_id(),
        request in proptest::option::of(arb_ascii_id()),
        at in any::<u64>(),
        nibble_idx in 0usize..128,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let other_pub = other_key.verifying_key().to_bytes();
        prop_assume!(pub_bytes != other_pub);

        let from = hex_encode_lower(&pub_bytes);
        let env = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        let mut t_kind = env.clone();
        t_kind.kind = flip_kind(env.kind);
        prop_assert!(t_kind.verify().is_err());

        let mut t_from = env.clone();
        t_from.from = hex_encode_lower(&other_pub);
        prop_assert!(t_from.verify().is_err());

        let mut t_to = env.clone();
        t_to.to.push('x');
        prop_assert!(t_to.verify().is_err());

        let mut t_aud = env.clone();
        t_aud.audience.push('x');
        prop_assert!(t_aud.verify().is_err());

        let mut t_id = env.clone();
        t_id.id = flip_hex_nibble(&env.id, 0);
        prop_assert!(t_id.verify().is_err());

        let mut t_req = env.clone();
        t_req.request = match &env.request {
            Some(r) => Some(format!("{r}x")),
            None => Some("injected".to_owned()),
        };
        prop_assert!(t_req.verify().is_err());

        let mut t_at = env.clone();
        t_at.at = env.at.wrapping_add(1);
        prop_assert!(t_at.verify().is_err());

        let mut t_sig = env;
        t_sig.signature = flip_hex_nibble(&t_sig.signature, nibble_idx);
        prop_assert!(t_sig.verify().is_err());
    }

    #[test]
    fn json_wire_roundtrip_omits_none_request_and_denies_unknown_fields(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_ascii_id(),
        audience in arb_ascii_id(),
        request in proptest::option::of(arb_ascii_id()),
        at in any::<u64>(),
        extra_key in "[a-z]{3,12}",
    ) {
        prop_assume!(
            !matches!(
                extra_key.as_str(),
                "kind" | "from" | "to" | "audience" | "id" | "request" | "at" | "signature"
            )
        );
        let key = SigningKey::from_bytes(&seed);
        let from = hex_encode_lower(&key.verifying_key().to_bytes());
        let env = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .unwrap();

        let mut val = serde_json::to_value(&env).unwrap();
        let obj = val.as_object().unwrap();
        if request.is_none() {
            prop_assert!(!obj.contains_key("request"));
        } else {
            prop_assert!(obj.contains_key("request"));
        }

        let decoded: Envelope = serde_json::from_value(val.clone()).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        val.as_object_mut()
            .unwrap()
            .insert(extra_key, serde_json::json!(true));
        prop_assert!(serde_json::from_value::<Envelope>(val).is_err());
    }
}
