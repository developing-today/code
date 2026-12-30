//! Property-based tests for `id_sync::envelope` (Run 155, Refs #10192).
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite runs strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no C/WASM FFI
//! exports or Roc platform shims.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use proptest::prelude::*;

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn arb_short_str() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{0,48}"
}

proptest! {
    #[test]
    fn prop_signed_envelope_verifies_and_roundtrips_json(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        uppercase_from in any::<bool>(),
        to in arb_short_str(),
        audience in arb_short_str(),
        request in proptest::option::of(arb_short_str()),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pub_hex = hex_encode_lower(&key.verifying_key().to_bytes());
        let from = if uppercase_from {
            pub_hex.to_ascii_uppercase()
        } else {
            pub_hex
        };

        let env = Envelope::signed(
            &key,
            kind,
            &from,
            &to,
            &audience,
            request.as_deref(),
            at,
        ).unwrap();

        prop_assert_eq!(env.kind, kind);
        prop_assert_eq!(&env.from, &from);
        prop_assert_eq!(&env.to, &to);
        prop_assert_eq!(&env.audience, &audience);
        prop_assert_eq!(&env.request, &request);
        prop_assert_eq!(env.at, at);
        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.id.chars().all(|c| c.is_ascii_hexdigit()));
        prop_assert!(env.signature.chars().all(|c| c.is_ascii_hexdigit()));

        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env).unwrap();
        let decoded: Envelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let body_a = serde_json::to_vec(&env.body()).unwrap();
        let body_b = serde_json::to_vec(&decoded.body()).unwrap();
        prop_assert_eq!(body_a, body_b);
    }

    #[test]
    fn prop_mismatched_or_malformed_sender_rejected_at_sign_time(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind in arb_kind(),
        bad_from in "[g-zG-Z !@#]{0,20}",
        at in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();

        let err_malformed = Envelope::signed(
            &key_a,
            kind,
            &bad_from,
            "recipient",
            "world-1",
            None,
            at,
        ).unwrap_err();
        prop_assert!(
            err_malformed
                .to_string()
                .contains("is not the signing key's account ID")
        );

        if pub_a != pub_b {
            let from_b = hex_encode_lower(&pub_b);
            let err_mismatch = Envelope::signed(
                &key_a,
                kind,
                &from_b,
                "recipient",
                "world-1",
                None,
                at,
            ).unwrap_err();
            prop_assert!(
                err_mismatch
                    .to_string()
                    .contains("is not the signing key's account ID")
            );
        }
    }

    #[test]
    fn prop_tampering_any_signed_field_breaks_verification(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in arb_short_str(),
        audience in arb_short_str(),
        request in proptest::option::of(arb_short_str()),
        at in any::<u64>(),
        sig_idx in 0usize..128usize,
    ) {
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
        ).unwrap();

        let mut t_kind = env.clone();
        t_kind.kind = match kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(t_kind.verify().is_err());

        let mut t_to = env.clone();
        t_to.to.push('x');
        prop_assert!(t_to.verify().is_err());

        let mut t_aud = env.clone();
        t_aud.audience.push('y');
        prop_assert!(t_aud.verify().is_err());

        let mut t_at = env.clone();
        t_at.at = t_at.at.wrapping_add(1);
        prop_assert!(t_at.verify().is_err());

        let mut t_req = env.clone();
        t_req.request = match &env.request {
            Some(r) => Some(format!("{r}z")),
            None => Some("injected".to_owned()),
        };
        prop_assert!(t_req.verify().is_err());

        let mut t_sig = env.clone();
        let mut bytes = t_sig.signature.into_bytes();
        bytes[sig_idx] = if bytes[sig_idx] == b'0' { b'1' } else { b'0' };
        t_sig.signature = String::from_utf8(bytes).unwrap();
        prop_assert!(t_sig.verify().is_err());
    }

    #[test]
    fn prop_envelope_json_denies_unknown_fields(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        extra_key in "[a-z_]{3,16}",
        extra_val in "[a-z0-9]{1,16}",
    ) {
        prop_assume!(
            !matches!(
                extra_key.as_str(),
                "kind" | "from" | "to" | "audience" | "id" | "request" | "at" | "signature"
            )
        );
        let key = SigningKey::from_bytes(&seed);
        let from = hex_encode_lower(&key.verifying_key().to_bytes());
        let env = Envelope::signed(&key, kind, &from, "to-id", "world-1", None, 42).unwrap();
        let mut val = serde_json::to_value(&env).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert(extra_key, serde_json::json!(extra_val));
        let err = serde_json::from_value::<Envelope>(val).unwrap_err();
        prop_assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn prop_envelope_kind_rejects_unknown_variants(
        unknown in "[a-z_]{1,24}",
    ) {
        prop_assume!(unknown != "friend_request" && unknown != "friend_accept");
        let raw = format!("\"{unknown}\"");
        prop_assert!(serde_json::from_str::<EnvelopeKind>(&raw).is_err());
    }
}

#[test]
fn friend_envelope_domain_constant_matches_contract() {
    assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
}
