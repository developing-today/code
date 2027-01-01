//! Property-based tests for `id_sync::envelope` (`Envelope`, `EnvelopeKind`,
//! Ed25519 signing/verification, JSON serialization, and tamper rejection).

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn signing_key_and_hex(seed: [u8; 32]) -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&seed);
    let from_hex = hex_encode(key.verifying_key().as_bytes());
    (key, from_hex)
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/@-]{1,48}"
}

fn arb_opt_request() -> impl Strategy<Value = Option<String>> {
    prop_oneof![Just(None), "[0-9a-f]{8,32}".prop_map(Some)]
}

#[test]
fn friend_envelope_domain_and_kind_json_representation() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
    assert_eq!(
        serde_json::to_string(&EnvelopeKind::FriendRequest)?,
        "\"friend_request\""
    );
    assert_eq!(
        serde_json::to_string(&EnvelopeKind::FriendAccept)?,
        "\"friend_accept\""
    );
    let req: EnvelopeKind = serde_json::from_str("\"friend_request\"")?;
    let acc: EnvelopeKind = serde_json::from_str("\"friend_accept\"")?;
    assert_eq!(req, EnvelopeKind::FriendRequest);
    assert_eq!(acc, EnvelopeKind::FriendAccept);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signed_envelope_verifies_and_roundtrips_json(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        request in arb_opt_request(),
        at in any::<u64>(),
    ) {
        let (key, from_hex) = signing_key_and_hex(seed);
        let env = Envelope::signed(
            &key,
            kind,
            &from_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("signing failed: {err}")))?;

        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(&env.from, &from_hex);
        prop_assert_eq!(&env.to, &to);
        prop_assert_eq!(&env.audience, &audience);
        prop_assert_eq!(&env.request, &request);
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        if request.is_none() {
            prop_assert!(!json.contains("\"request\""));
        }
        let decoded: Envelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn signed_envelope_generates_distinct_ids(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        at in any::<u64>(),
    ) {
        let (key, from_hex) = signing_key_and_hex(seed);
        let first = Envelope::signed(&key, kind, &from_hex, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("first sign failed: {err}")))?;
        let second = Envelope::signed(&key, kind, &from_hex, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("second sign failed: {err}")))?;

        prop_assert_ne!(&first.id, &second.id);
        prop_assert!(first.id.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert!(second.id.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert!(first.verify().is_ok());
        prop_assert!(second.verify().is_ok());
    }

    #[test]
    fn signed_rejects_wrong_from_key_or_malformed_hex(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        at in any::<u64>(),
    ) {
        let (key_a, hex_a) = signing_key_and_hex(seed_a);
        let (_key_b, hex_b) = signing_key_and_hex(seed_b);
        if hex_a != hex_b {
            prop_assert!(Envelope::signed(&key_a, kind, &hex_b, &to, &audience, None, at).is_err());
        }
        prop_assert!(Envelope::signed(&key_a, kind, "not-hex", &to, &audience, None, at).is_err());
        prop_assert!(Envelope::signed(&key_a, kind, &hex_a[..32], &to, &audience, None, at).is_err());
    }

    #[test]
    fn verify_rejects_any_tampered_field(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        request in arb_opt_request(),
        at in any::<u64>(),
    ) {
        let (key, from_hex) = signing_key_and_hex(seed);
        let base = Envelope::signed(
            &key,
            kind,
            &from_hex,
            &to,
            &audience,
            request.as_deref(),
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("signing failed: {err}")))?;

        let mut mod_kind = base.clone();
        mod_kind.kind = match base.kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(mod_kind.verify().is_err());

        let mut mod_to = base.clone();
        mod_to.to.push('x');
        prop_assert!(mod_to.verify().is_err());

        let mut mod_audience = base.clone();
        mod_audience.audience.push('y');
        prop_assert!(mod_audience.verify().is_err());

        let mut mod_id = base.clone();
        mod_id.id.push('0');
        prop_assert!(mod_id.verify().is_err());

        let mut mod_request = base.clone();
        mod_request.request = match &base.request {
            Some(_) => None,
            None => Some("deadbeef".to_owned()),
        };
        prop_assert!(mod_request.verify().is_err());

        let mut mod_at = base;
        mod_at.at = mod_at.at.wrapping_add(1);
        prop_assert!(mod_at.verify().is_err());
    }

    #[test]
    fn verify_rejects_corrupted_signature_or_swapped_from(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        flip_idx in 0usize..128usize,
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        at in any::<u64>(),
    ) {
        let (key_a, hex_a) = signing_key_and_hex(seed_a);
        let (_key_b, hex_b) = signing_key_and_hex(seed_b);
        let base = Envelope::signed(&key_a, kind, &hex_a, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("signing failed: {err}")))?;

        let mut flipped = base.clone();
        let mut bytes = flipped.signature.into_bytes();
        bytes[flip_idx] = if bytes[flip_idx] == b'0' { b'1' } else { b'0' };
        flipped.signature = String::from_utf8(bytes)
            .map_err(|err| TestCaseError::fail(format!("utf8 failed: {err}")))?;
        prop_assert!(flipped.verify().is_err());

        let mut truncated = base.clone();
        truncated.signature.truncate(126);
        prop_assert!(truncated.verify().is_err());

        if hex_a != hex_b {
            let mut wrong_from = base;
            wrong_from.from = hex_b;
            prop_assert!(wrong_from.verify().is_err());
        }
    }

    #[test]
    fn serde_rejects_unknown_fields(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_label(),
        audience in arb_label(),
        at in any::<u64>(),
    ) {
        let (key, from_hex) = signing_key_and_hex(seed);
        let env = Envelope::signed(&key, kind, &from_hex, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("signing failed: {err}")))?;
        let mut value = serde_json::to_value(&env)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::Value::Bool(true));
        }
        let res: Result<Envelope, _> = serde_json::from_value(value);
        prop_assert!(res.is_err());
    }
}
