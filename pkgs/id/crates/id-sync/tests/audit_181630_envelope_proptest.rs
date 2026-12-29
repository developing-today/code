//! Property-based tests for `id_sync::envelope`.
//!
//! Covers `Envelope::signed` and `Envelope::verify`, JSON round-trips
//! including `#[serde(deny_unknown_fields)]` and optional `request`,
//! sign-time sender/key binding enforcement (#8843), tamper refusal on
//! every signed field, and `FRIEND_ENVELOPE_DOMAIN`.
//!
//! Refs #10192, #4406, #8843.

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Valid friend envelopes sign with matching sender hex, verify,
    /// round-trip losslessly via JSON, and reject unknown JSON fields.
    #[test]
    fn prop_envelope_sign_verify_and_json_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[0-9a-f]{16,64}",
        audience in "[a-z0-9._-]{1,32}",
        request in proptest::option::of("[0-9a-f]{16,32}"),
        at in any::<u64>(),
    ) {
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
        let key = SigningKey::from_bytes(&key_bytes);
        let from = to_hex(&key.verifying_key().to_bytes());

        let env = Envelope::signed(&key, kind, &from, &to, &audience, request.as_deref(), at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(&env.from, &from);
        prop_assert_eq!(&env.to, &to);
        prop_assert_eq!(&env.audience, &audience);
        prop_assert_eq!(&env.request, &request);
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);

        env.verify()
            .map_err(|err| TestCaseError::fail(format!("Envelope::verify failed: {err}")))?;

        let json = serde_json::to_string(&env)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        if request.is_none() {
            prop_assert!(!json.contains("\"request\""));
        }
        let decoded: Envelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        decoded
            .verify()
            .map_err(|err| TestCaseError::fail(format!("decoded verify failed: {err}")))?;

        // `#[serde(deny_unknown_fields)]` rejects extra keys.
        let mut val: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("value parse failed: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!(1));
            prop_assert!(serde_json::from_value::<Envelope>(val).is_err());
        }
    }

    /// Signing with a foreign key or malformed sender is refused at sign time,
    /// and mutating any signed field invalidates `verify()`.
    #[test]
    fn prop_envelope_sender_binding_and_tamper_refusal(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        at in 1_u64..u64::MAX,
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let from_a = to_hex(&key_a.verifying_key().to_bytes());
        let from_b = to_hex(&key_b.verifying_key().to_bytes());

        // Malformed sender refused at sign time.
        prop_assert!(
            Envelope::signed(&key_a, EnvelopeKind::FriendRequest, "not-hex", &from_b, "world", None, at)
                .is_err()
        );
        if from_a != from_b {
            prop_assert!(
                Envelope::signed(&key_b, EnvelopeKind::FriendRequest, &from_a, &from_b, "world", None, at)
                    .is_err()
            );
        }

        let env = Envelope::signed(
            &key_a,
            EnvelopeKind::FriendRequest,
            &from_a,
            &from_b,
            "world",
            None,
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut t_kind = env.clone();
        t_kind.kind = EnvelopeKind::FriendAccept;
        prop_assert!(t_kind.verify().is_err());

        let mut t_to = env.clone();
        t_to.to.push('a');
        prop_assert!(t_to.verify().is_err());

        let mut t_aud = env.clone();
        t_aud.audience.push('x');
        prop_assert!(t_aud.verify().is_err());

        let mut t_at = env.clone();
        t_at.at = at.wrapping_add(1);
        prop_assert!(t_at.verify().is_err());

        let mut t_req = env.clone();
        t_req.request = Some("req-id".to_owned());
        prop_assert!(t_req.verify().is_err());

        let mut t_sig = env;
        t_sig.signature = "00".repeat(64);
        prop_assert!(t_sig.verify().is_err());
    }
}
